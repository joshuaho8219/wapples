"""Puts a simulated Bluetooth adapter on this computer's USB, and a pair of AirPods within its reach.

    python simulate.py "AirPods Pro 2" "Test AirPods"
"""

import asyncio
import logging
import os
import sys

from bumble.link import LocalLink

import airpods
import dongle


async def main():
    model = sys.argv[1] if len(sys.argv) > 1 else "AirPods Pro 2"
    name = sys.argv[2] if len(sys.argv) > 2 else "Test AirPods"
    link = LocalLink()
    adapter = dongle.Dongle(link)
    pods = airpods.Pods(model, name)
    pair = airpods.Simulation(link, pods)
    await pair.start()
    adapter.controller.around = [(pair.device.public_address, 0x240418, name)]
    print("ready", flush=True)
    await asyncio.gather(adapter.serve(), pair.broadcast(), pair.orders(), pods.speak())


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO, format="%(relativeCreated)d %(name)s %(message)s", stream=sys.stdout)
    for noisy in ("bumble", "asyncio"):
        logging.getLogger(noisy).setLevel(logging.WARNING)
    if os.environ.get("PODS_DEBUG"):
        logging.getLogger("bumble.avdtp").setLevel(logging.DEBUG)
        logging.getLogger("bumble.l2cap").setLevel(logging.DEBUG)
    asyncio.run(main())
