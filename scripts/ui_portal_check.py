"""Exercise the Linux desktop adapters against private, in-memory D-Bus services.

Run /usr/bin/python3 scripts/ui_portal_check.py from the Core checkout.
Requires dbus-run-session, python3-dbus, python3-gi and cached Cargo dependencies.
"""

import json
import os
from pathlib import Path
import subprocess
import sys


TEST = "ui::desktop::portal::tests::isolated_session"


def build():
    cmd = [
        "cargo", *sys.argv[1:], "test", "--offline", "--locked", "--no-run",
        "-p", "etas_host", "--features", "desktop", "--lib", "--message-format=json",
    ]
    output = subprocess.check_output(cmd, cwd=Path(__file__).resolve().parents[1], text=True)
    for line in output.splitlines():
        artifact = json.loads(line)
        if artifact.get("executable") and artifact["target"]["name"] == "etas_host":
            return artifact["executable"]
    raise RuntimeError("Missing etas_host test executable")


def fixture(binary):
    import dbus
    import dbus.mainloop.glib
    import dbus.service
    from gi.repository import GLib

    dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    names = [
        dbus.service.BusName(name, bus, do_not_queue=True)
        for name in ("org.freedesktop.portal.Desktop", "org.freedesktop.Notifications")
    ]
    events, requests = [], []

    class Request(dbus.service.Object):
        @dbus.service.method("org.freedesktop.portal.Request", in_signature="", out_signature="")
        def Close(self):
            events.append("closed")

        @dbus.service.signal("org.freedesktop.portal.Request", signature="ua{sv}")
        def Response(self, status, data):
            pass

    class Chooser(dbus.service.Object):
        @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
        def GetAll(self, interface):
            assert interface == "org.freedesktop.portal.FileChooser"
            return {"version": dbus.UInt32(4)}

        @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
        def Get(self, interface, prop):
            return self.GetAll(interface)[prop]

        def request(self, options, sender):
            token = options["handle_token"]
            sender = sender[1:].replace(".", "_")
            path = f"/org/freedesktop/portal/desktop/request/{sender}/{token}"
            requests.append(Request(bus, path))
            return dbus.ObjectPath(path)

        @dbus.service.method("org.freedesktop.portal.FileChooser", in_signature="ssa{sv}",
                             out_signature="o", sender_keyword="sender")
        def SaveFile(self, parent, title, options, sender=None):
            path = self.request(options, sender)
            assert options["filters"][0][1][0][1] == "*.txt"
            folder = Path(bytes(options["current_folder"])[:-1].decode())
            uri = (folder / options["current_name"]).as_uri()
            GLib.idle_add(requests[-1].Response, 0, {"uris": dbus.Array([uri], signature="s")})
            events.append("save")
            return path

        @dbus.service.method("org.freedesktop.portal.FileChooser", in_signature="ssa{sv}",
                             out_signature="o", sender_keyword="sender")
        def OpenFile(self, parent, title, options, sender=None):
            path = self.request(options, sender)
            if len(requests) == 2:
                GLib.idle_add(requests[-1].Response, 1, {})
            events.append("open")
            return path

    class Notification(dbus.service.Object):
        @dbus.service.method("org.freedesktop.Notifications",
                             in_signature="susssasa{sv}i", out_signature="u")
        def Notify(self, name, replacement, icon, title, body, actions, hints, timeout):
            assert title == "demo" and body == "test &lt;markup&gt;" and not actions
            events.append("notified")
            return dbus.UInt32(9)

    services = [
        Chooser(names[0], "/org/freedesktop/portal/desktop"),
        Notification(names[1], "/org/freedesktop/Notifications"),
    ]
    loop = GLib.MainLoop()
    proc = subprocess.Popen(
        [binary, "--ignored", "--exact", TEST],
        env={**os.environ, "ETAS_TEST_UI_BUS": os.environ["DBUS_SESSION_BUS_ADDRESS"]},
    )

    def poll():
        if proc.poll() is not None:
            loop.quit()
            return False
        return True

    GLib.timeout_add(50, poll)
    GLib.timeout_add_seconds(20, loop.quit)
    try:
        loop.run()
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait()
        for service in services:
            service.remove_from_connection()
    assert proc.returncode == 0
    assert events == ["save", "open", "open", "closed", "notified"], events
    print("Verified portal events", events)


if __name__ == "__main__":
    if os.environ.pop("ETAS_UI_PRIVATE_FIXTURE", None):
        fixture(sys.argv[1])
    else:
        subprocess.run(
            ["dbus-run-session", "--", sys.executable, __file__, build()],
            env={**os.environ, "ETAS_UI_PRIVATE_FIXTURE": "1"},
            check=True,
        )
