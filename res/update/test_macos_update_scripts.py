import plistlib
import socket
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


REPOSITORY_ROOT = Path(__file__).resolve().parents[2]
MACOS_SOURCE = (REPOSITORY_ROOT / "src/platform/macos.rs").read_text(
    encoding="utf-8"
)
DAEMON_SCRIPT = (
    REPOSITORY_ROOT / "src/platform/privileges_scripts/update.scpt"
).read_text(encoding="utf-8")
INSTALL_SCRIPT = (
    REPOSITORY_ROOT / "src/platform/privileges_scripts/install.scpt"
).read_text(encoding="utf-8")
DAEMON_PLIST = (
    REPOSITORY_ROOT / "src/platform/privileges_scripts/daemon.plist"
).read_text(encoding="utf-8")
AGENT_PLIST = (
    REPOSITORY_ROOT / "src/platform/privileges_scripts/agent.plist"
).read_text(encoding="utf-8")
BUILD_SCRIPT = (REPOSITORY_ROOT / "build.py").read_text(encoding="utf-8")
SIGN_SCRIPT = (
    REPOSITORY_ROOT / ".github/scripts/sign-macos-app.sh"
).read_text(encoding="utf-8")
MANUAL_SCRIPT = MACOS_SOURCE.split(
    'const PRIVILEGED_UPDATE_BODY: &str = r#"', 1
)[1].split('"#;', 1)[0]


def write_bundle_id(app, bundle_id):
    if bundle_id is None:
        return
    info = app / "Contents/Info.plist"
    info.parent.mkdir(parents=True)
    info.write_bytes(plistlib.dumps({"CFBundleIdentifier": bundle_id}))


class MacosUpdateScriptTests(unittest.TestCase):
    def test_bundle_uses_embedded_product_named_service_executable(self):
        relative_service_path = "Contents/MacOS/IzzbieDeskService"
        embedded_macos_path = (
            "/Applications/IzzbieZero.app/Contents/SharedSupport/"
            "IzzbieDesk.app/Contents/MacOS/"
        )
        daemon_plist = plistlib.loads(DAEMON_PLIST.encode())
        agent_plist = plistlib.loads(AGENT_PLIST.encode())

        self.assertIn(relative_service_path, BUILD_SCRIPT)
        self.assertIn(relative_service_path, SIGN_SCRIPT)
        self.assertIn(relative_service_path, DAEMON_SCRIPT)
        self.assertIn('const MACOS_SERVICE_EXECUTABLE: &str = "IzzbieDeskService";', MACOS_SOURCE)
        self.assertEqual(
            daemon_plist["ProgramArguments"],
            [embedded_macos_path + "IzzbieDeskService"],
        )
        self.assertEqual(daemon_plist["WorkingDirectory"], embedded_macos_path)
        self.assertEqual(
            agent_plist["ProgramArguments"],
            [embedded_macos_path + "IzzbieDesk", "--server"],
        )
        self.assertEqual(agent_plist["WorkingDirectory"], embedded_macos_path)
        self.assertNotIn("/Applications/IzzbieDesk.app", INSTALL_SCRIPT)
        self.assertNotIn("/usr/bin/ditto", INSTALL_SCRIPT)
        self.assertNotIn("/Applications/IzzbieDesk.app", MACOS_SOURCE)
        self.assertNotIn("Contents/MacOS/service", DAEMON_PLIST)
        self.assertNotIn("Contents/MacOS/service", DAEMON_SCRIPT)

    @unittest.skipUnless(sys.platform == "darwin", "requires macOS AppleScript")
    def test_daemon_update_rejects_stale_ipc_sockets(self):
        with tempfile.TemporaryDirectory(dir="/tmp") as directory:
            for check in ("check_service", "check_agent"):
                with self.subTest(check=check), socket.socket(
                    socket.AF_UNIX, socket.SOCK_STREAM
                ) as listener:
                    path = str(Path(directory) / check)
                    listener.bind(path)
                    listener.listen(1)
                    script = DAEMON_SCRIPT.split("  set sh to", 1)[0]
                    script += f"  return {check}\nend run\n"
                    script = script.replace("/tmp/RustDesk-service/ipc_service", path)
                    script = script.replace("/tmp/RustDesk-$uid/ipc", path)
                    command = subprocess.check_output(
                        ["osascript", "-e", script, "test", "0", "", ""],
                        text=True,
                        timeout=10,
                    )
                    command = "launchctl() { echo 'state = running'; }; " + command
                    args = ["/bin/sh", "-c", command]
                    self.assertEqual(subprocess.call(args, timeout=10), 0)
                    listener.setblocking(False)
                    with self.assertRaises(BlockingIOError):
                        connection, _ = listener.accept()
                        connection.close()
                    listener.close()
                    self.assertNotEqual(subprocess.call(args, timeout=10), 0)

    @unittest.skipUnless(sys.platform == "darwin", "requires macOS AppleScript")
    def test_manual_update_requires_matching_bundle_identity(self):
        validation = next(
            line for line in MANUAL_SCRIPT.splitlines()
            if "set validate_verified_app" in line
        )
        script = "\n".join([
            "on run {app_bundle, expected_bundle_id}",
            "set app_bundle_q to quoted form of app_bundle",
            'set installed_info_q to quoted form of (app_bundle & "/Contents/Info.plist")',
            "set expected_bundle_id_q to quoted form of expected_bundle_id",
            validation,
            "return validate_verified_app",
            "end run",
        ])
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        bundle_id = "com.carriez.rustdesk"
        cases = (
            ("new", None, bundle_id, 0),
            ("installed", bundle_id, bundle_id, 0),
            ("wrong_candidate", None, "example.other", 1),
            ("wrong_destination", "example.other", bundle_id, 1),
        )
        for name, installed_id, candidate_id, exit_code in cases:
            with self.subTest(case=name):
                installed = root / name / "installed.app"
                candidate = root / name / "candidate.app"
                write_bundle_id(installed, installed_id)
                write_bundle_id(candidate, candidate_id)
                command = subprocess.check_output(
                    ["osascript", "-e", script, str(installed), bundle_id],
                    text=True, timeout=10,
                )
                result = subprocess.run(
                    ["/bin/sh", "-c", 'set -e; verified_app="$1"; ' + command,
                     "update-test", str(candidate)],
                    text=True, capture_output=True, timeout=10,
                )
                self.assertEqual(result.returncode, exit_code, result.stderr)


if __name__ == "__main__":
    unittest.main()
