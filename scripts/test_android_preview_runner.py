#!/usr/bin/env python3
"""The SAF runner fails promptly when its native picker selector fails."""

import os
from pathlib import Path
import signal
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]

# How long the stub-driven runner may take before the test calls it hung.
#
# This bound is an assertion about the runner KILLING a stuck driver, not a
# performance budget: its stubs hold `flutter drive` open for 60 s, so any bound
# comfortably under a minute still fails a runner that waits for the driver
# instead of stopping it. It was 20 s, which is where this went wrong — the same
# run measures 15 s on Debian and 17-19 s on Windows (three consecutive Windows
# runs: 19.16 s, 19.20 s, 19.26 s), so a host a little slower than the day it was
# written crossed the bound and the failure read as
# `subprocess.TimeoutExpired: Command ['bash', ... 'run-android-preview-check.sh',
# 'saf', ...] timed out after 20 seconds` — a red hygiene lane that named the
# stub script rather than anything wrong with the product. Measured, not assumed:
# the same commit passed on Debian and failed in the Windows gate twice.
STUB_RUNNER_TIMEOUT_SECONDS = 45


def run_runner(arguments: list[str], *, env: dict[str, str],
               timeout: int) -> subprocess.CompletedProcess[str]:
    """Run the Android preview runner and reap its whole process session.

    The runner starts background collectors and helper processes. They inherit
    the runner's session, but a plain `subprocess.run` waits only for the direct
    child: an orphaned grandchild can still append to the caller's output
    directory while a `TemporaryDirectory` is being removed, which surfaces as
    `OSError: [Errno 39] Directory not empty` during teardown. Starting the
    runner in its own session and killing that session after it returns removes
    every descendant before the test cleans up.
    """
    # Capture through files, never pipes: a leftover background writer that
    # inherited a pipe would keep `communicate()` waiting for EOF and turn every
    # run into a timeout. `wait()` returns when the runner itself exits; the
    # session kill below then removes any survivor before the caller reads the
    # output and removes its temporary directory.
    with tempfile.TemporaryFile(mode="w+") as stdout_file, \
            tempfile.TemporaryFile(mode="w+") as stderr_file:
        process = subprocess.Popen(
            ["bash", str(ROOT / "scripts/run-android-preview-check.sh"),
             *arguments],
            cwd=ROOT,
            env=env,
            stdout=stdout_file,
            stderr=stderr_file,
            start_new_session=True,
        )
        timed_out = False
        try:
            process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
        finally:
            kill_session(process)
            process.wait()
        stdout_file.seek(0)
        stderr_file.seek(0)
        stdout = stdout_file.read()
        stderr = stderr_file.read()
    if timed_out:
        raise subprocess.TimeoutExpired(
            process.args, timeout, output=stdout, stderr=stderr)
    return subprocess.CompletedProcess(
        process.args, process.returncode, stdout, stderr)


def kill_session(process: subprocess.Popen[str]) -> None:
    """Kill every process left in the runner's session, including orphans.

    Windows has no process groups in this sense: `os.killpg` does not exist there, so the
    first version of this helper raised AttributeError and two of the three tests errored
    with a traceback instead of asserting anything. `Popen` is started with
    `start_new_session=True` on POSIX, but the kill has to branch on the platform that
    actually provides the call.
    """
    if hasattr(os, "killpg"):
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass
        return
    # Windows: terminate the child only. A grandchild is left to the stub process, which is
    # what these tests run -- they never spawn a real Android toolchain.
    try:
        process.kill()
    except (ProcessLookupError, PermissionError, OSError):
        pass


class AndroidPreviewRunnerTests(unittest.TestCase):
    def test_recovery_driver_relaunches_without_rerunning_preview_setup(self) -> None:
        runner = (ROOT / "scripts/run-android-preview-check.sh").read_text()
        self.assertIn('drive_args+=(--keep-app-running)', runner)
        force_stop = runner.index('shell am force-stop "$app_id"')
        recovery_drive = runner.index("--driver=test_driver/android_saf_recovery.dart")
        new_pid = runner.index('new_pid="$(adb -s "$android_device_id" shell pidof')
        self.assertGreater(recovery_drive, force_stop)
        self.assertGreater(new_pid, recovery_drive)
        recovery_probe = runner[new_pid : runner.index("done", new_pid)]
        self.assertIn("|| true)", recovery_probe)
        self.assertIn('process_observer_log="$recovery_output/android-process-observer.log"', runner)
        self.assertNotIn("launch_product_main_activity", runner)
        self.assertIn("preview APK embeds its integration-test setup", runner)

    def test_picker_failure_stops_a_stalled_flutter_drive(self) -> None:
        with tempfile.TemporaryDirectory(prefix="or-android-runner-test-") as temp:
            root = Path(temp)
            binaries = root / "bin"
            binaries.mkdir()
            runner_temp = root / "runner-temp"
            runner_temp.mkdir()
            output = root / "acceptance"
            output.mkdir()
            events = root / "events.log"
            emulator_pid = runner_temp / "android-emulator.pid"
            emulator_pid.write_text(f"{os.getpid()}\n")

            adb = binaries / "adb"
            adb.write_text(
                "#!/usr/bin/env bash\n"
                f'echo adb:"$*" >> "{events}"\n'
                "if [[ \"$*\" == *' logcat -b '* ]]; then sleep 60; exit; fi\n"
                "if [[ \"$*\" == *' shell echo or-ready'* ]]; then echo or-ready; exit; fi\n"
                "if [[ \"$*\" == *' get-state'* ]]; then echo device; exit; fi\n"
                "exit 0\n"
            )
            flutter = binaries / "flutter"
            # `/bin/sleep`, not `sleep`: the stub directory holds a `sleep` that exits at
            # once (it removes the settle waits the other cases would spend), so the
            # relative spelling made this "stalled" driver finish instantly — and the
            # stop this test exists to check was then never exercised. Proved: dropping
            # `stop_process_tree "$drive_pid"` from the picker-failure branch left the
            # lane GREEN, because the drive it was supposed to stop had already gone.
            flutter.write_text(
                f"#!/usr/bin/env bash\necho flutter >> {events}\nexec /bin/sleep 60\n"
            )
            timeout = binaries / "timeout"
            timeout.write_text("#!/usr/bin/env bash\nshift\nexec \"$@\"\n")
            python = binaries / "python3"
            python.write_text(
                "#!/usr/bin/env bash\n"
                f'echo python:"$*" >> "{events}"\n'
                "case \"$1\" in\n"
                "  */select_android_saf_document.py) echo 'picker diagnostic'; exit 7;;\n"
                "  *) exit 0;;\n"
                "esac\n"
            )
            for executable in (adb, flutter, timeout, python):
                executable.chmod(0o755)

            env = os.environ | {
                # The stub adb/flutter answer instantly, so the settle wait the
                # real runner needs between guest probes would only add dead
                # time: it was 26 s of a 71 s gate, with nothing under test.
                "OR_ANDROID_PROBE_INTERVAL": "0",
                "PATH": f"{binaries}{os.pathsep}{os.environ['PATH']}",
                "RUNNER_TEMP": str(runner_temp),
                "GITHUB_WORKSPACE": str(ROOT),
                "OR_ANDROID_ACCEPTANCE_OUTPUT": str(output),
                "OR_ANDROID_SAF_FLOW": "export",
            }
            try:
                result = run_runner(
                    [
                        "saf",
                        "integration_test.dart",
                        "driver.dart",
                        "fixture.apk",
                        "recovery.apk",
                    ],
                    env=env,
                    timeout=STUB_RUNNER_TIMEOUT_SECONDS,
                )
            except subprocess.TimeoutExpired as error:
                self.fail(
                    f"runner did not stop promptly: {error.stdout!r} {error.stderr!r}; "
                    f"events={events.read_text() if events.exists() else 'none'}"
                )
            event_output = events.read_text() if events.exists() else "none"

        self.assertNotEqual(result.returncode, 0)
        self.assertIn(
            "picker diagnostic",
            result.stderr,
            f"code={result.returncode} stdout={result.stdout!r} stderr={result.stderr!r} events={event_output!r}",
        )

    def test_background_resume_uses_the_emulator_launcher(self) -> None:
        with tempfile.TemporaryDirectory(prefix="or-android-resume-test-") as temp:
            root = Path(temp)
            binaries = root / "bin"
            binaries.mkdir()
            runner_temp = root / "runner-temp"
            runner_temp.mkdir()
            output = root / "acceptance"
            output.mkdir()
            events = root / "events.log"
            (runner_temp / "android-emulator.pid").write_text(f"{os.getpid()}\n")

            adb = binaries / "adb"
            signal_queries = root / "signal-queries"
            adb.write_text(
                "#!/usr/bin/env bash\n"
                f'echo adb:"$*" >> "{events}"\n'
                "if [[ \"$*\" == *' shell run-as io.github.huou07.or_app rm -f files/or-saf-background-requested'* ]]; then exit 0; fi\n"
                "if [[ \"$*\" == *' shell run-as io.github.huou07.or_app cat files/or-saf-background-requested'* ]]; then\n"
                f'  query_count=0; [[ -f "{signal_queries}" ]] && read -r query_count < "{signal_queries}"\n'
                "  query_count=$((query_count + 1))\n"
                f'  printf "%s\\n" "$query_count" > "{signal_queries}"\n'
                "  if ((query_count >= 2)); then echo -n ANDROID_SAF_BACKGROUND_RELAUNCH_REQUESTED; fi\n"
                "  exit 0\n"
                "fi\n"
                "if [[ \"$*\" == *' logcat -b '* ]]; then sleep 60; exit; fi\n"
                "if [[ \"$*\" == *' shell echo or-ready'* ]]; then echo or-ready; exit; fi\n"
                "if [[ \"$*\" == *' get-state'* ]]; then echo device; exit; fi\n"
                "exit 0\n"
            )
            flutter = binaries / "flutter"
            flutter.write_text(
                "#!/usr/bin/env bash\n"
                f'cat >> "$OR_ANDROID_ACCEPTANCE_OUTPUT/android-guest-saf.log" <<\'LOG\'\n'
                "ANDROID_SAF_DOCUMENTS_UI_READY\n"
                "LOG\n"
                "/bin/sleep 15\n"
            )
            timeout = binaries / "timeout"
            timeout.write_text("#!/usr/bin/env bash\nshift\nexec \"$@\"\n")
            python = binaries / "python3"
            python.write_text(
                "#!/usr/bin/env bash\n"
                f'echo python:"$*" >> "{events}"\n'
                "if [[ \"$1\" == */select_android_saf_document.py ]]; then\n"
                "  /bin/sleep 12\n"
                f'  echo selector-finished >> "{events}"\n'
                "fi\n"
                "exit 0\n"
            )
            stub_sleep = binaries / "sleep"
            stub_sleep.write_text("#!/usr/bin/env bash\nexit 0\n")
            for executable in (adb, flutter, timeout, python, stub_sleep):
                executable.chmod(0o755)

            env = os.environ | {
                # The stub adb/flutter answer instantly, so the settle wait the
                # real runner needs between guest probes would only add dead
                # time: it was 26 s of a 71 s gate, with nothing under test.
                "OR_ANDROID_PROBE_INTERVAL": "0",
                "PATH": f"{binaries}{os.pathsep}{os.environ['PATH']}",
                "RUNNER_TEMP": str(runner_temp),
                "GITHUB_WORKSPACE": str(ROOT),
                "OR_ANDROID_ACCEPTANCE_OUTPUT": str(output),
            }
            result = run_runner(
                [
                    "saf",
                    "integration_test.dart",
                    "driver.dart",
                    "fixture.apk",
                    "recovery.apk",
                ],
                env=env,
                timeout=STUB_RUNNER_TIMEOUT_SECONDS,
            )
            event_output = events.read_text() if events.exists() else "none"
            guest_output = (
                output / "android-guest-saf.log"
            ).read_text() if (output / "android-guest-saf.log").exists() else "none"
            driver_output = (
                output / "android-driver-saf.log"
            ).read_text() if (output / "android-driver-saf.log").exists() else "none"
            lifecycle_status = (
                output / "android-lifecycle-saf.status"
            ).read_text() if (output / "android-lifecycle-saf.status").exists() else "none"
            lifecycle_signal_log = (
                output / "android-lifecycle-saf-signal.log"
            ).read_text() if (output / "android-lifecycle-saf-signal.log").exists() else "none"

        self.assertNotEqual(result.returncode, 0)
        self.assertIn(
            "process recovery APK is missing",
            result.stderr,
            f"code={result.returncode} stdout={result.stdout!r} stderr={result.stderr!r} events={event_output!r}",
        )
        clear_event = "shell run-as io.github.huou07.or_app rm -f files/or-saf-background-requested"
        read_event = "shell run-as io.github.huou07.or_app cat files/or-saf-background-requested"
        launch_event = "shell monkey -p io.github.huou07.or_app 1"
        self.assertIn(clear_event, event_output)
        self.assertIn(read_event, event_output)
        self.assertIn(launch_event, event_output)
        self.assertLess(event_output.index(read_event), event_output.index(launch_event))
        self.assertIn("selector-finished", event_output)
        self.assertLess(event_output.index(launch_event), event_output.index("selector-finished"))
        self.assertNotIn("ANDROID_SAF_BACKGROUND_RELAUNCH_REQUESTED", guest_output)
        self.assertNotIn("ANDROID_SAF_BACKGROUND_CONTROL_COMPLETE", driver_output)
        self.assertIn("pending", lifecycle_signal_log)
        self.assertIn("ANDROID_SAF_BACKGROUND_RELAUNCH_REQUESTED", lifecycle_signal_log)
        self.assertEqual(lifecycle_status.strip(), "0")


if __name__ == "__main__":
    unittest.main()
