"""A Bluetooth adapter that is not there.

Windows sees it as one on USB, through usbip-win2, and loads its own drivers for it. Behind it is the
controller of Google's Bumble, which shares the air with whatever else is simulated in this process.
"""

import asyncio
import logging
import struct

from bumble import controller, hci

log = logging.getLogger("dongle")

# For tests only, from the numbers that pid.codes has set aside for that.
VENDOR, PRODUCT = 0x1209, 0x0001
NAMES = ["", "Wapples", "Simulated Bluetooth Adapter", "000000000001"]

DEVICE = struct.pack("<BBHBBBBHHHBBBB", 18, 1, 0x0200, 0xE0, 1, 1, 64, VENDOR, PRODUCT, 0x0100, 1, 2, 3, 1)


def endpoint(address, kind, size, interval):
    return struct.pack("<BBBBHB", 7, 5, address, kind, size, interval)


def configuration():
    out = struct.pack("<BBBBBBBBB", 9, 4, 0, 0, 3, 0xE0, 1, 1, 0)
    out += endpoint(0x81, 3, 16, 1) + endpoint(0x02, 2, 64, 0) + endpoint(0x82, 2, 64, 0)
    for alternate, size in enumerate([0, 9, 17, 25, 33, 49]):
        out += struct.pack("<BBBBBBBBB", 9, 4, 1, alternate, 2, 0xE0, 1, 1, 0)
        out += endpoint(0x03, 1, size, 1) + endpoint(0x83, 1, size, 1)
    return struct.pack("<BBHBBBBB", 9, 2, 9 + len(out), 2, 1, 0, 0xE0, 50) + out


CONFIGURATION = configuration()
STALL, GONE = -32, -104


class Controller(controller.Controller):
    """Bumble's, with what Windows asks of one besides."""

    # As a common adapter says it of itself.
    hci_version = lmp_version = 9
    manufacturer_company_identifier = 0x0A12
    lmp_features = int.from_bytes(bytes.fromhex("bffe0ffedbff7b87" "0000000000000000" "0000000000000000"), "little")
    lmp_features_max_page_number = 2
    acl_data_packet_length = 1021
    total_num_acl_data_packets = 8
    le_acl_data_packet_length = 251
    total_num_le_acl_data_packets = 8
    # Nothing but what every adapter with low energy can do.
    le_features = hci.LeFeatureMask.LE_ENCRYPTION
    le_states = bytes.fromhex("ffffffffff030000")

    # Everything in range that can be found: address, class of device, name.
    around = ()

    def on_packet(self, packet):
        try:
            p = hci.HCI_Packet.from_bytes(packet)
        except Exception as e:  # noqa: BLE001
            log.warning("[%s] not understood: %s (%s)", self.name, packet.hex(), e)
            p = None
        if packet[0] == 1:
            code = packet[1] | packet[2] << 8
            name = p.name if p is not None and "OGF" not in p.name else f"command {code:04x}"
            log.info("[%s] < %s %s", self.name, name, packet[4:24].hex())
            own = OWN.get(code)
            if own:
                return getattr(self, own)(code, packet[4:], p)
            if p is None or not hasattr(self, "on_" + p.name.lower()):
                return self.unknown(code, name, p)
        if p is not None:
            try:
                return self.on_hci_packet(p)
            except Exception as e:  # noqa: BLE001
                log.exception("[%s] failed: %s", self.name, e)
        if packet[0] == 1:
            self.answer(packet[1] | packet[2] << 8, b"\x01")

    def unknown(self, code, name, command):
        """Something to set is taken note of. Anything else is not known here."""
        if isinstance(command, hci.HCI_AsyncCommand):
            log.warning("[%s] refused: %s", self.name, command)
            return self.status(code, 1)
        sets = any(w in name for w in ("_WRITE_", "_SET_", "_CHANGE_LOCAL", "_HOST_"))
        if not sets:
            log.warning("[%s] unknown: %s", self.name, name)
        self.answer(code, b"\x00" if sets else b"\x01")

    def answer(self, opcode, parameters):
        """What a command comes back with."""
        self.event(0x0E, struct.pack("<BH", 1, opcode) + parameters)

    def event(self, code, parameters):
        if self.host:
            self.host.on_packet(bytes([4, code, len(parameters)]) + parameters)

    def status(self, code, error=0):
        """What one comes back with that takes its time."""
        self.event(0x0F, struct.pack("<BBH", error, 1, code))

    # ---- Looking for devices

    def inquiry(self, code, raw, _):
        self.status(code)
        loop = asyncio.get_running_loop()
        for i, (address, kind, name) in enumerate(self.around):
            data = name.encode()
            data = (bytes([len(data) + 1, 9]) + data).ljust(240, b"\0")
            body = b"\x01" + bytes(address) + b"\x01\x00" + kind.to_bytes(3, "little") + b"\x00\x00" + b"\xc4" + data
            loop.call_later(0.3 + 0.2 * i, self.event, 0x2F, body)
        self.search = loop.call_later(raw[3] * 1.28, self.event, 0x01, b"\x00")

    def inquiry_cancel(self, code, *_):
        if getattr(self, "search", None):
            self.search.cancel()
        self.answer(code, b"\x00")

    # ---- Connections

    def there(self, raw):
        """Whether whoever has this address would answer, and is not in its case or out of reach."""
        peer = self.link.find_classic_controller(hci.Address(raw[:6], hci.Address.PUBLIC_DEVICE_ADDRESS))
        return peer is not None and getattr(peer, "awake", True)

    def create_connection(self, code, raw, command):
        if self.there(raw):
            return self.on_hci_packet(command)
        self.status(code)
        body = b"\x04\x00\x00" + raw[:6] + b"\x01\x00"
        asyncio.get_running_loop().call_later(5.1, self.event, 0x03, body)

    def create_connection_cancel(self, code, raw, _):
        self.answer(code, b"\x02" + raw[:6])

    def remote_name(self, code, raw, command):
        if self.there(raw):
            return self.on_hci_packet(command)
        self.status(code)
        asyncio.get_running_loop().call_later(5.1, self.event, 0x07, b"\x04" + raw[:6] + bytes(248))

    def to_whom(self, raw):
        return self.find_classic_connection_by_handle(int.from_bytes(raw[:2], "little") & 0xFFF)

    def authentication(self, code, raw, _):
        connection = self.to_whom(raw)
        self.status(code, 0 if connection else 2)
        if connection:
            # It has to be asked for a key from before first. If there is none, they pair.
            connection.ssp_state.is_initiator = True
            self.event(0x17, bytes(connection.peer_address))

    def encryption(self, code, raw, _):
        connection = self.to_whom(raw)
        self.status(code, 0 if connection else 2)
        if connection:
            self.encrypted(connection, 2 if raw[2] else 0)

    def encrypted(self, connection, on):
        """Both sides hear of it."""
        self.event(0x08, struct.pack("<BHB", 0, connection.handle, on))
        peer = self.link.find_classic_controller(connection.peer_address)
        back = peer and peer.classic_connections.get(self.public_address)
        if back:
            peer.event(0x08, struct.pack("<BHB", 0, back.handle, on))

    def secure(self, address):
        """Encrypt a connection from this side, as those do who have been paired before. The other side is asked for
        the key that it has kept."""
        peer = self.link.find_classic_controller(address)
        if peer and self.classic_connections.get(address):
            peer.asked = True
            peer.event(0x17, bytes(self.public_address))

    def key(self, code, raw, command):
        if not self.__dict__.pop("asked", False):
            return self.on_hci_packet(command)
        self.answer(code, b"\x00" + raw[:6])
        connection = self.classic_connections.get(hci.Address(raw[:6], hci.Address.PUBLIC_DEVICE_ADDRESS))
        if connection:
            self.encrypted(connection, 2)

    # ---- Calls

    def call(self, code, raw, _):
        """A connection for the sound of a call. Nothing is ever heard on it."""
        connection = self.to_whom(raw)
        self.status(code, 0 if connection else 2)
        if connection:
            body = struct.pack("<BH", 0, CALL) + bytes(connection.peer_address) + struct.pack("<BBBHHB", 2, 12, 0, 60, 60, 3)
            self.event(0x2C, body)

    def hang_up(self, code, raw, command):
        if int.from_bytes(raw[:2], "little") != CALL:
            return self.on_hci_packet(command)
        self.status(code)
        self.event(0x05, struct.pack("<BHB", 0, CALL, 0x16))

    def version(self, code, raw, _):
        self.status(code)
        self.event(0x0C, b"\x00" + raw[:2] + struct.pack("<BHH", 9, 0x004C, 0x1234))

    def clock_offset(self, code, raw, _):
        self.status(code)
        self.event(0x1C, b"\x00" + raw[:2] + b"\x34\x12")

    def packet_type(self, code, raw, _):
        self.status(code)
        self.event(0x1D, b"\x00" + raw[:4])

    def qos(self, code, raw, _):
        self.status(code)
        self.event(0x0D, b"\x00" + raw[:20])

    # ---- What is asked about a connection, and about this adapter

    def about(self, code, raw, _):
        self.answer(code, b"\x00" + raw[:2] + ABOUT[code])

    def role(self, code, raw, _):
        connection = self.to_whom(raw)
        self.answer(code, b"\x00" + raw[:2] + bytes([int(connection.role) if connection else 0]))

    def simply(self, code, *_):
        self.answer(code, SIMPLY[code])


CALL = 0x0060
# What it can be told, as a common adapter says it.
COMMANDS = bytes.fromhex("ffffff03fe" + "ff" * 19 + "61f7ffff7f").ljust(64, b"\0")
# What a question about a connection is answered with, after the connection itself.
ABOUT = {
    0x080C: b"\x05\x00",  # Read Link Policy Settings
    0x080D: b"",  # Write Link Policy Settings
    0x0811: b"",  # Sniff Subrating
    0x0C36: b"\x00\x7d",  # Read Link Supervision Timeout
    0x0C37: b"",  # Write Link Supervision Timeout
    0x0C28: b"",  # Write Automatic Flush Timeout
    0x0C2D: b"\x04",  # Read Transmit Power Level
    0x1403: b"\xff",  # Read Link Quality
    0x1405: b"\xc8",  # Read RSSI
    0x1406: b"\x01" + b"\xff" * 9 + b"\x7f",  # Read AFH Channel Map
    0x1408: b"\x10",  # Read Encryption Key Size
}
SIMPLY = {
    0x1002: b"\x00" + COMMANDS,  # Read Local Supported Commands
    0x0C0D: b"\x00\x10\x00\x00\x00",  # Read Stored Link Key
    0x0C12: b"\x00\x00\x00",  # Delete Stored Link Key
    0x0C58: b"\x00\x04",  # Read Inquiry Response Transmit Power Level
    0x100B: b"\x00\x00\x00",  # Read Local Supported Codecs
}
OWN = {
    0x0401: "inquiry",
    0x0402: "inquiry_cancel",
    0x0405: "create_connection",
    0x0406: "hang_up",
    0x0408: "create_connection_cancel",
    0x040B: "key",
    0x040F: "packet_type",
    0x0411: "authentication",
    0x0413: "encryption",
    0x0419: "remote_name",
    0x041D: "version",
    0x041F: "clock_offset",
    0x0428: "call",
    0x043D: "call",
    0x0807: "qos",
    0x0809: "role",
    **{code: "about" for code in ABOUT},
    **{code: "simply" for code in SIMPLY},
}


class Dongle:
    """The adapter as a device on USB, for one computer at a time."""

    def __init__(self, link, address="C0:11:EC:70:00:01"):
        self.controller = Controller("adapter", link=link, public_address=address)
        self.controller.host = self
        self.events, self.data = asyncio.Queue(), asyncio.Queue()
        self.rest = {1: b"", 2: b""}
        self.held = b""
        self.waiting = {}
        self.writer = None
        self.alternate = 0
        self.submitted = 0

    # ---- From the controller

    def on_packet(self, packet):
        packet = bytes(packet)
        if packet[0] == 4:
            log.info("> event %02x %s", packet[1], packet[3:40].hex())
            self.events.put_nowait(packet[1:])
        elif packet[0] == 2:
            self.data.put_nowait(packet[1:])

    # ---- On the wire

    async def serve(self, port=3240):
        server = await asyncio.start_server(self.client, "127.0.0.1", port)
        log.info("listening on %d", port)
        async with server:
            await server.serve_forever()

    def described(self):
        path = b"/wapples/1-1".ljust(256, b"\0") + b"1-1".ljust(32, b"\0")
        # Bus 1, device 1, full speed.
        return path + struct.pack(">IIIHHHBBBBBB", 1, 1, 2, VENDOR, PRODUCT, 0x0100, 0xE0, 1, 1, 1, 1, 2)

    async def client(self, reader, writer):
        try:
            version, code, _ = struct.unpack(">HHI", await reader.readexactly(8))
            log.info("client asks %04x (version %04x)", code, version)
            if code == 0x8005:
                body = struct.pack(">I", 1) + self.described() + bytes([0xE0, 1, 1, 0]) * 2
                writer.write(struct.pack(">HHI", version, 5, 0) + body)
                await writer.drain()
            elif code == 0x8003:
                busid = (await reader.readexactly(32)).rstrip(b"\0").decode()
                log.info("attached as %s", busid)
                writer.write(struct.pack(">HHI", version, 3, 0) + self.described())
                await writer.drain()
                await self.run(reader, writer)
        except (asyncio.IncompleteReadError, ConnectionError) as e:
            log.info("client left: %r", e)
        finally:
            writer.close()

    async def run(self, reader, writer):
        self.writer = writer
        try:
            while True:
                head = await reader.readexactly(48)
                command, number, _, inwards, ep = struct.unpack(">IIIII", head[:20])
                if command == 1:
                    _, length, start, packets, interval = struct.unpack(">IiiiI", head[20:40])
                    setup = head[40:48]
                    data = await reader.readexactly(length) if not inwards and length > 0 else b""
                    packets = max(packets, 0) if ep == 3 else 0
                    parts = [struct.unpack(">IIII", await reader.readexactly(16)) for _ in range(packets)]
                    self.submitted += 1
                    task = asyncio.ensure_future(self.submit(number, inwards, ep, length, setup, data, parts, start))
                    self.waiting[number] = task
                    task.add_done_callback(lambda t, n=number: self.waiting.pop(n, None))
                elif command == 2:
                    (which,) = struct.unpack(">I", head[20:24])
                    task = self.waiting.pop(which, None)
                    if task:
                        task.cancel()
                    writer.write(struct.pack(">IIIIIi", 4, number, 0, 0, 0, GONE if task else 0) + bytes(24))
                else:
                    log.warning("unknown request %d", command)
                    return
        finally:
            for t in list(self.waiting.values()):
                t.cancel()
            self.writer = None

    def done(self, number, status, data=b"", parts=(), length=None):
        if self.writer is None:
            return
        size = len(data) if length is None else length
        head = struct.pack(">IIIII", 3, number, 0, 0, 0) + struct.pack(">iiiii", status, size, 0, len(parts) or -1, 0) + bytes(8)
        tail = b"".join(struct.pack(">IIII", *p) for p in parts)
        self.writer.write(head + data + tail)

    async def submit(self, number, inwards, ep, length, setup, data, parts, start):
        try:
            if ep == 0:
                out = self.control(setup, data)
                if out is None:
                    self.done(number, STALL)
                elif inwards:
                    self.done(number, 0, out[:length])
                else:
                    self.done(number, 0, length=length)
            elif ep == 3:
                # Sound of calls: as if there were silence.
                await asyncio.sleep(max(len(parts), 1) / 1000)
                back = [(o, n, 0 if inwards else n, 0) for o, n, _, _ in parts]
                self.done(number, 0, b"", back, 0 if inwards else length)
            elif inwards:
                # Those that wait for the same thing get it in the order in which they came.
                lock = self.__dict__.setdefault(f"lock{ep}", asyncio.Lock())
                async with lock:
                    if not self.rest[ep]:
                        self.rest[ep] = await (self.events if ep == 1 else self.data).get()
                    out, self.rest[ep] = self.rest[ep][:length], self.rest[ep][length:]
                    self.done(number, 0, out)
            else:
                self.held += data
                while len(self.held) >= 4:
                    size = 4 + int.from_bytes(self.held[2:4], "little")
                    if len(self.held) < size:
                        break
                    packet, self.held = self.held[:size], self.held[size:]
                    self.controller.on_packet(b"\x02" + packet)
                self.done(number, 0, length=length)
        except asyncio.CancelledError:
            pass
        except Exception as e:  # noqa: BLE001
            log.exception("request failed: %s", e)
            self.done(number, STALL)

    def control(self, setup, data):
        kind, request, value, index, length = struct.unpack("<BBHHH", setup)
        if kind & 0x60 == 0x20 and not kind & 0x80:
            self.controller.on_packet(b"\x01" + data)
            return b""
        if kind & 0x60:
            log.info("request refused: %s", setup.hex())
            return None
        if request == 6:
            which, n = value >> 8, value & 0xFF
            log.info("descriptor %d/%d asked", which, n)
            if which == 1:
                return DEVICE
            if which == 2:
                return CONFIGURATION
            if which == 3 and n == 0:
                return bytes([4, 3, 9, 4])
            if which == 3 and n < len(NAMES):
                s = NAMES[n].encode("utf-16-le")
                return bytes([len(s) + 2, 3]) + s
            return None
        if request == 0:
            return b"\x00\x00"
        if request == 8:
            return b"\x01"
        if request == 10:
            return bytes([self.alternate if index == 1 else 0])
        if request == 11:
            if index == 1:
                self.alternate = value
            return b""
        return b"" if request in (1, 3, 9) else None
