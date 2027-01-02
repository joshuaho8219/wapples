"""A pair of AirPods that is not there: what it broadcasts, which services it has, and how it answers on
the channel that Apple's devices control it by. What is known of that is from the documentation of
LibrePods and from super-airpods."""

import asyncio
import json
import logging
import math
import pathlib
import struct

from bumble import a2dp, avdtp, avrcp, core, hci, hfp, l2cap, rfcomm, sdp
from bumble.device import Device, DeviceConfiguration
from bumble.host import Host
from bumble.pairing import PairingConfig, PairingDelegate
from bumble.transport.common import AsyncPipeSink
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

from dongle import Controller

log = logging.getLogger("airpods")


def lenient(take):
    """Windows also says for how long sound may wait to be sent, which Bumble takes for a reason to refuse."""
    kinds = l2cap.L2CAP_Configure_Request.ParameterType
    known = (kinds.MTU, kinds.RETRANSMISSION_AND_FLOW_CONTROL, kinds.FCS)

    def configure(self, request):
        options = l2cap.L2CAP_Control_Frame.decode_configuration_options(request.options)
        request.options = l2cap.L2CAP_Control_Frame.encode_configuration_options([o for o in options if o[0] in known])
        return take(self, request)

    return configure


l2cap.ClassicChannel.on_configure_request = lenient(l2cap.ClassicChannel.on_configure_request)

MODELS = {
    "AirPods 2": (0x200F, "A2032"),
    "AirPods 3": (0x2013, "A2565"),
    "AirPods 4": (0x2019, "A3053"),
    "AirPods 4 (ANC)": (0x201B, "A3056"),
    "AirPods Pro": (0x200E, "A2084"),
    "AirPods Pro 2": (0x2024, "A3048"),
    "AirPods Pro 3": (0x2027, "A3063"),
    "AirPods Max": (0x201F, "A3184"),
}
# Kept on the pair from one connection to the next: what each setting is to begin with.
SETTINGS = {
    0x0D: [2],  # listening mode: noise cancellation
    0x16: [1, 1],  # press and hold, right and left: listening modes
    0x17: [0],  # press speed
    0x18: [0],  # press and hold duration
    0x1A: [0x0E],  # listening modes to go through
    0x1B: [2],  # noise cancellation with one AirPod
    0x1C: [2],  # which way the crown turns
    0x1F: [0x46, 0x50],  # volume of tones
    0x23: [0],  # volume swipe speed
    0x24: [0, 3],  # press once to mute, twice to hang up
    0x25: [1],  # volume swipe
    0x26: [1],  # personalized volume
    0x28: [2],  # conversation awareness
    0x2C: [1, 2],  # hearing aid: set up, off
    0x2E: [50],  # adaptive audio
    0x31: [1],  # sounds of the case
    0x33: [2],  # hearing assist
    0x35: [2],  # pause when falling asleep
    0x3B: [1],  # optimized charging
}
HAS = {
    "AirPods 2": [],
    "AirPods 3": [0x16, 0x17, 0x18, 0x1F],
    "AirPods 4": [0x16, 0x17, 0x18, 0x1F, 0x26, 0x35],
    "AirPods Pro": [0x0D, 0x16, 0x17, 0x18, 0x1A, 0x1B, 0x1F],
    "AirPods Max": [0x0D, 0x16, 0x17, 0x18, 0x1A, 0x1C, 0x1F],
}
HEAD = bytes([4, 0, 4, 0])


def tone():
    """What their microphone hears: a tone of 1000 Hz, in the pieces that they send it in."""
    b, out = (pathlib.Path(__file__).parent / "tone.eld").read_bytes(), []
    while b:
        out.append(b[1 : 1 + b[0]])
        b = b[1 + b[0] :]
    return out


def encrypt(key, block):
    e = Cipher(algorithms.AES(key), modes.ECB()).encryptor()
    return e.update(block) + e.finalize()


class Pods:
    """What the pair is like at the moment, and what it says and understands."""

    def __init__(self, model, name, irk=bytes(range(16)), key=bytes(range(16, 32))):
        self.model, self.name = model, name
        self.product, self.number = MODELS[model]
        self.irk, self.key = irk, key
        self.level = {"left": 83, "right": 91, "case": 64, "headphone": 72}
        self.charging = {"left": False, "right": False, "case": False, "headphone": False}
        # Each in an ear, out, or in the case.
        self.place = {"left": "case", "right": "case"}
        self.lid = False
        self.settings = {k: list(v) for k, v in SETTINGS.items() if k in HAS.get(model, SETTINGS)}
        self.assist = bytes([0x84, 0, 2, 1, 2, 2]) + struct.pack("<32f", *([50.0] * 32))
        self.equalizer = [1, 50, 50, 50]
        self.flags = self.listening = False
        self.up = self.sounding = False
        # Whether it ignores that somebody wants its microphone.
        self.deaf = False
        self.heard = []
        self.streams = {}
        self.send = None
        self.round = 0

    @property
    def single(self):
        return self.model == "AirPods Max"

    # ---- Broadcasts

    def beacon(self):
        """What it broadcasts while it is in use or its case is open, after Apple's number."""
        level, charging, place = self.level, self.charging, self.place
        tens = lambda part: min(level[part] // 10, 10) if level[part] is not None else 15
        status, lid = 0x01 | 0x20, 0x31 if self.lid else 0x39
        if self.single:
            status |= 0x02 if place["left"] == "ear" else 0
            pods, case = 0xF0 | tens("headphone"), 0x0F | (charging["headphone"] << 4)
            plain = [0xFF, level["headphone"] | charging["headphone"] << 7, 0xFF]
        else:
            both = place["left"] == place["right"] == "case"
            one = (place["left"] == "case") != (place["right"] == "case")
            status |= 0x04 if both else 0x10 if one else 0
            first, second = ("left", "right")
            if place["left"] == "case":
                status |= 0x40
                first, second = second, first
            status |= (0x02 if place[first] == "ear" else 0) | (0x08 if place[second] == "ear" else 0)
            pods = tens("right") << 4 | tens("left")
            seen = level["case"] is not None and (self.lid or both or one)
            flags = charging["left"] | charging["right"] << 1 | charging["case"] << 2
            case = flags << 4 | (tens("case") if seen else 15)
            part = lambda p: 0xFF if level[p] is None else level[p] | charging[p] << 7
            plain = [part("left"), part("right"), part("case") if seen else 0xFF]
        # Whether anybody is connected, and what for.
        link = 0 if not self.up else 5 if self.sounding else 4
        body = struct.pack("<BBBHBBBBBB", 0x07, 0x19, 0x01, self.product, status, pods, case, lid, 0, link)
        sealed = encrypt(self.key, bytes([1] + plain).ljust(16, b"\x5a"))
        return body + sealed

    def address(self):
        """An address that only those who have the pair's key can tell to be its own."""
        self.round += 1
        rand = bytes([0x40 | self.round >> 16 & 0x3F, self.round >> 8 & 0xFF, self.round & 0xFF])
        return encrypt(self.irk[::-1], bytes(13) + rand)[13:][::-1] + rand[::-1]

    # ---- The control channel

    def say(self, opcode, body):
        if self.send:
            self.send(HEAD + struct.pack("<H", opcode) + bytes(body))

    def battery(self):
        kind = lambda p: 4 if self.level[p] is None else 1 if self.charging[p] else 2
        parts = [(1, "headphone")] if self.single else [(4, "left"), (2, "right"), (8, "case")]
        self.say(0x04, [len(parts)] + [x for n, p in parts for x in (n, 1, self.level[p] or 0, kind(p), 1)])

    def ears(self):
        where = {"ear": 0, "out": 1, "case": 2}
        self.say(0x06, [where[self.place["left"]], where[self.place["right"]]])

    def setting(self, which):
        self.say(0x09, [which] + (self.settings[which] + [0, 0, 0, 0])[:4])

    def told(self):
        """Everything that it tells whoever asks to be kept posted."""
        words = [self.name, self.number, "Apple Inc.", "SERIALCASE01", "81.2675000075000000.6503", "81.2675000075000000.6503", "1.0.0"]
        words += ["com.apple.accessory.updater.app.71", "SERIALLEFT01", "SERIALRIGHT1", "8454624"]
        text = b"".join(w.encode() + b"\0" for w in words)
        self.say(0x1D, bytes([2, 0xD5, 0, 4, 0]) + text)
        self.say(0x08, [1])
        self.battery()
        self.ears()
        for which in self.settings:
            self.setting(which)
        if 0x2C in self.settings:
            self.say(0x53, self.assist)
            self.say(0x63, bytes([5, 0, 1]) + bytes(self.equalizer))

    def take(self, packet):
        """Something from the computer."""
        self.heard.append(packet.hex())
        log.info("heard %s", packet.hex())
        if packet[:8] == bytes([0, 0, 4, 0, 1, 0, 2, 0]):
            self.send(bytes([1, 0, 4, 0, 0, 0, 1, 0, 3, 0, 0, 0, 0, 0, 0, 0]))
            return
        if packet[:4] != HEAD or len(packet) < 6:
            return
        opcode, body = packet[4] | packet[5] << 8, packet[6:]
        if opcode == 0x4D:
            self.flags = True
        elif opcode == 0x0F:
            self.listening = True
            self.told()
        elif opcode == 0x09 and body:
            self.change(body[0], list(body[1:]))
        elif opcode == 0x30:
            self.say(0x31, bytes([2, 1, 0, 16, 0]) + self.irk + bytes([4, 0, 16, 0]) + self.key)
        elif opcode == 0x1A:
            self.name = body[3 : 3 + body[1]].decode()
        elif opcode == 0x53:
            self.assist = bytes(body)
        elif opcode == 0x63:
            self.equalizer = list(body[3:7])
            self.say(0x63, bytes([5, 0, 1]) + bytes(self.equalizer))
        elif opcode == 0x17 and len(body) > 20:
            # Somebody wants to know how the head is held, or stop knowing.
            self.streams["head"] = any(body[-4:])
        elif opcode == 0x58 and not self.deaf:
            self.streams["microphone"] = body[2] == 9
            self.say(0x0E, bytes(6) + bytes([0x20 if self.streams["microphone"] else 0]))

    def posture(self, side, up):
        """How the head is held, in degrees."""
        frame = bytearray(HEAD + bytes([0x17, 0, 0, 0, 0x10, 0]) + bytes(70))
        raw = lambda v: max(-32000, min(32000, int(v / 180 * 32000)))
        struct.pack_into("<hh", frame, 45, raw(up + side), raw(up - side))
        if self.send and self.streams.get("head"):
            self.send(bytes(frame))

    async def swing(self, nod):
        """Somebody nods, or shakes their head."""
        for i in range(50):
            v = 12 * math.sin(i / 25 * 2 * math.pi * 1.8)
            self.posture(0 if nod else v, v if nod else 0)
            await asyncio.sleep(0.04)

    async def speak(self):
        """Send the microphone for as long as somebody wants it."""
        voice, ticks, at = tone(), 1000, 0
        while True:
            await asyncio.sleep(0.03)
            if not (self.send and self.streams.get("microphone")):
                continue
            body = b""
            for _ in range(4):
                piece = voice[at % len(voice)]
                body += struct.pack("<IB", ticks, len(piece)) + piece
                at, ticks = at + 1, ticks + 180
            self.say(0x58, bytes([1, 0]) + bytes(14) + body)

    def change(self, which, value):
        if which in (0x01, 0x0A, 0x20, 0x34, 0x39):
            # These it takes, and never mentions.
            self.settings[which] = value[:2]
            return
        if which not in self.settings:
            return
        if which == 0x0D and value[0] == 4 and not self.flags:
            value = [2, 0, 0, 0]
        keep = len(SETTINGS.get(which, [0]))
        self.settings[which] = value[:keep]
        self.setting(which)

    def do(self, order):
        """What a test has happen to it."""
        what = order.get("do")
        if what == "lid":
            self.lid = order["open"]
        elif what == "wear":
            self.place.update({k: v for k, v in order.items() if k in self.place})
            self.ears()
            self.battery()
        elif what == "battery":
            for part in self.level:
                if part in order:
                    self.level[part] = order[part]
                if part + "_charging" in order:
                    self.charging[part] = order[part + "_charging"]
            self.battery()
        elif what == "speak":
            self.say(0x4B, [2, 0, 1, order["level"]])
        elif what == "press":
            self.say(0x19, [order["kind"], order.get("side", 1)])
        elif what == "mode":
            self.settings[0x0D] = [order["mode"]]
            self.setting(0x0D)
        elif what in ("nod", "shake"):
            asyncio.ensure_future(self.swing(what == "nod"))
        elif what == "deaf":
            self.deaf = order["on"]
        elif what == "forget":
            self.heard.clear()
        now = {f"{k:02x}": bytes(v).hex() for k, v in sorted(self.settings.items())}
        return {
            "name": self.name,
            "settings": now,
            "equalizer": self.equalizer,
            "assist": self.assist[:6].hex(),
            "heard": self.heard[-60:],
            "streams": self.streams,
            "connected": self.send is not None,
        }


def text(value):
    return sdp.DataElement.text_string(value.encode())


def records(pods):
    """Its services, as it lists them to whoever asks."""
    number, short = sdp.DataElement.unsigned_integer_16, sdp.DataElement.uuid
    attribute, sequence = sdp.ServiceAttribute, sdp.DataElement.sequence
    browse = attribute(sdp.SDP_BROWSE_GROUP_LIST_ATTRIBUTE_ID, sequence([short(sdp.SDP_PUBLIC_BROWSE_ROOT)]))
    handle = lambda n: attribute(sdp.SDP_SERVICE_RECORD_HANDLE_ATTRIBUTE_ID, sdp.DataElement.unsigned_integer_32(n))
    control = [
        handle(0x10001),
        attribute(sdp.SDP_SERVICE_CLASS_ID_LIST_ATTRIBUTE_ID, sequence([short(core.UUID("74EC2172-0BAD-4D01-8F77-997B2BE0722A"))])),
        attribute(sdp.SDP_PROTOCOL_DESCRIPTOR_LIST_ATTRIBUTE_ID, sequence([sequence([short(core.BT_L2CAP_PROTOCOL_ID), number(0x1001)])])),
        browse,
        attribute(0x0100, text("AAP Server")),
    ]
    identity = [
        handle(0x10002),
        attribute(sdp.SDP_SERVICE_CLASS_ID_LIST_ATTRIBUTE_ID, sequence([short(core.UUID.from_16_bits(0x1200))])),
        browse,
        attribute(0x0200, number(0x0103)),
        attribute(0x0201, number(0x004C)),
        attribute(0x0202, number(pods.product)),
        attribute(0x0203, number(0x0100)),
        attribute(0x0204, sdp.DataElement.boolean(True)),
        attribute(0x0205, number(1)),
    ]
    return {
        0x10001: control,
        0x10002: identity,
        0x10003: a2dp.make_audio_sink_service_sdp_records(0x10003),
        0x10004: avrcp.ControllerServiceSdpRecord(0x10004).to_service_attributes(),
        0x10005: avrcp.TargetServiceSdpRecord(0x10005).to_service_attributes(),
        0x10006: hfp.make_hf_sdp_records(0x10006, 8, calls()),
    }


def calls():
    return hfp.HfConfiguration(
        supported_hf_features=[hfp.HfFeature.REMOTE_VOLUME_CONTROL, hfp.HfFeature.CODEC_NEGOTIATION],
        supported_hf_indicators=[],
        supported_audio_codecs=[hfp.AudioCodec.CVSD, hfp.AudioCodec.MSBC],
    )


class Delegate(PairingDelegate):
    """Agrees to everybody, as AirPods do with their case open."""

    def __init__(self):
        super().__init__(PairingDelegate.IoCapability.NO_OUTPUT_NO_INPUT)


class Simulation:
    """The pair on the air: one radio for what it broadcasts, and one that is connected to."""

    def __init__(self, link, pods, address="A0:B1:C2:D3:E4:F5"):
        self.pods = pods
        self.link = link
        self.radio = Controller("pods", link=link, public_address=address)
        self.air = Controller("beacon", link=link, public_address="A0:B1:C2:D3:E4:F6")
        self.radio.awake = True
        config = DeviceConfiguration(name=pods.name, class_of_device=0x240418)
        config.classic_enabled, config.le_enabled = True, False
        # Windows would use whatever else is offered here.
        config.l2cap_extended_features = [l2cap.L2CAP_Information_Request.ExtendedFeatures.FIXED_CHANNELS]
        config.keystore = None
        self.device = Device(config=config, host=Host(self.radio, AsyncPipeSink(self.radio)))
        self.device.public_address = hci.Address(address, hci.Address.PUBLIC_DEVICE_ADDRESS)
        self.device.sdp_service_records = records(pods)
        self.device.pairing_config_factory = lambda _: PairingConfig(sc=True, mitm=False, bonding=True, delegate=Delegate())
        self.device.create_l2cap_server(l2cap.ClassicChannelSpec(psm=0x1001), self.controlled)
        self.sound = avdtp.Listener.for_device(self.device)
        self.sound.on("connection", self.sounding)
        self.remote = avrcp.Protocol()
        self.remote.listen(self.device)
        self.lines = rfcomm.Server(self.device)
        self.lines.listen(self.called, 8)
        self.device.on("connection", self.connected)
        self.played = 0
        # Somebody has been paired with them.
        self.paired = False

    def connected(self, connection):
        log.info("connected by %s", connection.peer_address)
        self.pods.up = True
        if self.paired:
            asyncio.get_running_loop().call_later(0.15, self.radio.secure, connection.peer_address)

        def gone(reason):
            log.info("disconnected (%s)", reason)
            self.pods.up, self.pods.send = False, None
            self.paired |= bool(connection.is_encrypted)

        connection.on("disconnection", gone)

    def controlled(self, channel):
        log.info("control channel")

        def opened():
            self.pods.flags = self.pods.listening = False
            self.pods.send = channel.write

        def closed():
            self.pods.send = None

        channel.on("open", opened)
        channel.on("close", closed)
        channel.sink = lambda packet: self.pods.take(bytes(packet))

    def sounding(self, protocol):
        log.info("sound connection")
        sbc = a2dp.SbcMediaCodecInformation(
            sampling_frequency=a2dp.SbcMediaCodecInformation.SamplingFrequency(0x0F),
            channel_mode=a2dp.SbcMediaCodecInformation.ChannelMode(0x0F),
            block_length=a2dp.SbcMediaCodecInformation.BlockLength(0x0F),
            subbands=a2dp.SbcMediaCodecInformation.Subbands(0x03),
            allocation_method=a2dp.SbcMediaCodecInformation.AllocationMethod(0x03),
            minimum_bitpool_value=2,
            maximum_bitpool_value=53,
        )
        sink = protocol.add_sink(avdtp.MediaCodecCapabilities(avdtp.MediaType.AUDIO, a2dp.CodecType.SBC, sbc))

        def packet(p):
            self.played += len(p.payload)

        sink.on("rtp_packet", packet)

    def called(self, line):
        log.info("line for calls")
        protocol = hfp.HfProtocol(line, calls())
        asyncio.ensure_future(protocol.run())

    async def start(self):
        await self.device.power_on()
        await self.device.set_discoverable(True)
        await self.device.set_connectable(True)

    async def broadcast(self):
        """Send what the pair broadcasts, as often as it does."""
        from bumble import ll

        while True:
            p = self.pods
            if p.lid or p.up or any(v != "case" for v in p.place.values()):
                address = hci.Address(p.address(), hci.Address.RANDOM_DEVICE_ADDRESS)
                body = b"\x4c\x00" + p.beacon()
                data = bytes([2, 1, 0x1A, len(body) + 1, 0xFF]) + body
                # More than fits is not sent, and the flags are what can be done without.
                data = data if len(data) <= 31 else data[3:]
                self.link.send_advertising_pdu(self.air, ll.AdvInd(advertiser_address=address, data=data))
            await asyncio.sleep(0.25)

    async def orders(self, port=3241):
        """Lines of JSON from the test, each answered with how things stand."""

        async def client(reader, writer):
            while line := await reader.readline():
                try:
                    order = json.loads(line)
                    if order.get("do") == "awake":
                        self.radio.awake = order["on"]
                    elif order.get("do") == "leave":
                        for c in list(self.device.connections.values()):
                            await c.disconnect()
                    out = self.pods.do(order)
                    out.update(up=self.pods.up, played=self.played)
                except Exception as e:  # noqa: BLE001
                    out = {"error": repr(e)}
                writer.write(json.dumps(out).encode() + b"\n")
                await writer.drain()

        server = await asyncio.start_server(client, "127.0.0.1", port)
        async with server:
            await server.serve_forever()
