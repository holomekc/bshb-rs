"""Test doubles for code that uses bshb, such as the Home Assistant integration's tests.

`FakeController(host, installation)` is an in-memory controller reachable as `host` (which
must end in `.invalid`): `bshb.public_information`, `bshb.pair` and `bshb.Hub.connect` run
the real library against it. State changes sent by commands are applied and pushed back as
events, like the controller does.
"""

from bshb._core import FakeController

__all__ = ["FakeController"]
