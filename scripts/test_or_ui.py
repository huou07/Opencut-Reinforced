#!/usr/bin/env python3
"""Hermetic checks for the agent-facing UI harness contract.

`scripts/or_ui.py` is the instrument behind every UI claim, so the parts that
decide whether a claim is admissible are checked without Xvfb, a device or a
network:

* a scenario file is validated before anything runs, and a malformed one is a
  usage error (exit 2), never a silent pass;
* the shipped scenarios are structurally valid, name semantic selectors only, and
  never contain a screen coordinate;
* the negative control (`scripts/ui_scenarios/wrong-selector.json`) exists and is
  the file the harness's own documentation points at, so the loud-failure
  behaviour has a runnable trigger;
* the runner starts the app on an EMPTY host: every store the shell would
  otherwise read from the developer's support directory is handed an in-memory
  one, because a runner that inherits `tabs.json` starts inside whatever project
  the last scenario left open;
* the compact guard is registered at the two named compact viewports.

The real end-to-end runs need Xvfb (Linux) or a booted guest (Android) and are
therefore not part of `check-repo.sh`; what is checked here is that the harness
would have to fail loudly when it should.
"""
from __future__ import annotations

import argparse
import importlib.util
import json
import re
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
SCRIPT = ROOT / "scripts" / "or_ui.py"
SCENARIOS = ROOT / "scripts" / "ui_scenarios"
SELECTOR_KEYS = {"key", "key_regex", "label", "label_regex", "text", "role", "within"}
COORDINATE_KEYS = {"x", "y", "dx", "dy", "offset", "position", "point", "rect", "center"}


def load():
    spec = importlib.util.spec_from_file_location("or_ui_under_test", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(module)
    return module


class ScenarioContractCase(unittest.TestCase):
    def setUp(self) -> None:
        self.module = load()

    def shipped_scenarios(self):
        for path in sorted(SCENARIOS.glob("*.json")):
            # A provenance record sits beside the media it describes, so the
            # fixture directory also holds JSON that is data, not a scenario.
            if path.name.endswith(".orprovenance.json"):
                continue
            yield path, json.loads(path.read_text(encoding="utf-8"))

    def test_the_shipped_scenarios_are_present_and_valid(self) -> None:
        names = {path.name for path in SCENARIOS.glob("*.json")}
        self.assertTrue({"editor-journey.json", "compact-editor-journey.json",
                         "interaction-latency.json", "overwrite-insert.json",
                         "ripple-trim.json", "slip-roll-slide.json",
                         "track-reorder.json", "audio-cleanup.json",
                         "wrong-selector.json"}.issubset(names),
                        names)
        for path, payload in self.shipped_scenarios():
            with self.subTest(scenario=path.name):
                loaded = self.module.load_scenario(path)
                self.assertTrue(loaded["name"])
                self.assertTrue(loaded["steps"])

    def test_no_scenario_acts_by_screen_coordinate(self) -> None:
        for path, payload in self.shipped_scenarios():
            if path.name == "wrong-selector.json":
                candidate_set = payload.get("viewport", {})
                self.assertIsInstance(candidate_set, dict)
            for index, step in enumerate(payload["steps"]):
                with self.subTest(scenario=path.name, step=index):
                    self.assertNotIn("at", step, "a step names a coordinate")
                    selector = step.get("selector")
                    if selector is None:
                        continue
                    self.assertIsInstance(selector, dict)
                    named = set(selector) & SELECTOR_KEYS
                    self.assertTrue(named, f"step {index} has no semantic selector: {selector}")
                    for key in selector:
                        self.assertNotIn(key, COORDINATE_KEYS,
                                         f"step {index} selector uses a coordinate key: {key}")
                    within = selector.get("within")
                    if within is not None:
                        self.assertTrue(set(within) <= {"key", "type"},
                                        f"step {index} within scope is not semantic: {within}")

    def test_a_malformed_scenario_is_a_usage_error_not_a_pass(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            bad = Path(directory) / "bad.json"
            bad.write_text("{\"name\": \"bad\"}", encoding="utf-8")
            completed = subprocess.run(
                [sys.executable, str(SCRIPT), "--report-dir", directory, "run", str(bad)],
                cwd=ROOT, capture_output=True, text=True, timeout=120)
            self.assertEqual(completed.returncode, 2, completed.stdout + completed.stderr)
            self.assertIn("no steps", completed.stderr)
            not_json = Path(directory) / "not.json"
            not_json.write_text("this is not json", encoding="utf-8")
            completed = subprocess.run(
                [sys.executable, str(SCRIPT), "--report-dir", directory, "run", str(not_json)],
                cwd=ROOT, capture_output=True, text=True, timeout=120)
            self.assertEqual(completed.returncode, 2)
            self.assertIn("not JSON", completed.stderr)

    def test_a_viewport_must_be_two_numbers(self) -> None:
        with self.assertRaises(self.module.ScenarioError):
            self.module.parse_viewport("wide")
        with self.assertRaises(self.module.ScenarioError):
            self.module.parse_viewport("10x10")
        self.assertEqual(self.module.parse_viewport("320x440"), (320, 440))

    def test_act_requires_a_semantic_selector(self) -> None:
        parser = self.module.command_parser()
        args = parser.parse_args(["act", "--op", "tap"])
        with self.assertRaises(self.module.ScenarioError):
            self.module.build_command_scenario(args)

    def test_the_runner_starts_the_app_on_an_empty_host(self) -> None:
        # A scenario whose first step is `nav-projects` passed or failed depending
        # on what the PREVIOUS run left in the developer's support directory: with a
        # restored tab the app opens in the editor and there is no navigation rail,
        # so the step failed with "no widget matched {key: nav-projects}". The runner
        # now injects every store it would otherwise inherit.
        source = (ROOT / "apps" / "or_app" / "integration_test"
                  / "or_ui_scenario_test.dart").read_text(encoding="utf-8")
        for injected in ("sessionStore: MemorySessionStore()",
                         "deliveryMemoryStore: InMemoryDeliveryMemoryStore()",
                         "recentProjectStore: InMemoryRecentProjectStore()",
                         "editorSettingsStore: EditorSettingsStore("):
            self.assertIn(injected, source,
                          f"the runner inherits host state: {injected} is missing")

    def test_a_scenario_that_names_one_platforms_hardware_declares_it(self) -> None:
        # The sweep that ran all 139 shipped scenarios on Debian reported five
        # FAILs that were not defects: `performance-profiles` waited 60 s for
        # `h264_videotoolbox (hardware)` and `performance-profiles-windows` for
        # `h264_mf (hardware)`, neither of which a Linux build can ever list
        # (`H264_ENCODER_CANDIDATES` in `crates/or_media/src/encoder.rs` is
        # per-`cfg(target_os)`); `performance-receipt` waited for
        # `Encoding with h264_videotoolbox`; and `production-voice-music` waited
        # for the installed macOS voice `Linh (vi_VN)`, which on Linux comes from
        # `espeak-ng`. Each was a true statement about a Mac and a false one about
        # the machine it ran on, and none of the five declared `hosts` -- the field
        # `require_supported_host` exists to read.
        #
        # The token map is small on purpose. It lists the names a build literally
        # cannot print on another system, not every word a journey happens to
        # contain: a scenario that says "macOS" in prose about TCC state is not a
        # macOS-only journey, and refusing it would teach people to delete the
        # word rather than declare the fact.
        platform_tokens = {
            "macos": ("h264_videotoolbox", "VideoToolbox", "Linh (vi_VN)"),
            "windows": ("h264_mf", "Media Foundation"),
            "linux": ("h264_vaapi", "VAAPI"),
        }

        def strings_in(steps):
            for step in steps:
                for key in ("text", "label", "label_regex", "value"):
                    value = step.get(key)
                    if isinstance(value, str):
                        yield value
                nested = step.get("steps")
                if isinstance(nested, list):
                    yield from strings_in(nested)

        offenders = []
        for path, payload in self.shipped_scenarios():
            declared = set(payload.get("hosts") or [])
            blob = "\n".join(strings_in(payload["steps"]))
            named = {
                host
                for host, tokens in platform_tokens.items()
                if any(token in blob for token in tokens)
            }
            if named and declared != named:
                offenders.append(
                    f"{path.name} names {sorted(named)} hardware but declares "
                    f"hosts={sorted(declared) or None}"
                )
        self.assertEqual(
            offenders, [],
            "a scenario that can only hold on one platform must declare it; "
            "otherwise the sweep reports a Mac's answer as a Linux defect",
        )

    def test_no_scenario_reads_an_effect_row_in_the_pre_14_spelling(self) -> None:
        # An effect row is written `{"kind": …, "parameters": {…}}` since project
        # schema 14 (`crates/or_core/src/timeline.rs`, `impl Serialize for
        # EffectReference`). The older `"value"` key is still READ by the loader, so
        # nothing in the engine complained — but a scenario that asserts on
        # `…effects.N.value.amount_milli` reads a key the current build never writes,
        # and `expect_file_json` fails with
        # `expected <path> to be 100 but it is null`.
        #
        # Eleven such assertions across seven shipped scenarios had that shape and
        # stayed that way because each one lives inside a journey nobody had run to
        # that step on this host. `effect-reorder-remove` is the one that surfaced it;
        # this test is what stops the other ten from coming back.
        offenders = []
        for path, payload in self.shipped_scenarios():
            for index, step in enumerate(payload["steps"]):
                target = step.get("path")
                if not isinstance(target, str):
                    continue
                if re.search(r"effects\.\d+\.value\.", target):
                    offenders.append(f"{path.name} step {index}: {target}")
        self.assertEqual(
            offenders, [],
            "a scenario reads an effect row through the pre-14 key; the writer says "
            "'parameters'",
        )

    def test_a_scenario_that_needs_host_state_declares_it(self) -> None:
        # Three more journeys asserted machine state nothing checked, and each one
        # read as a product defect in the sweep:
        #
        #   speech-model-manager   asserts a remove control for a model it never
        #                          said had to be downloaded. On a host whose one
        #                          downloaded model is Base rather than Small it fails
        #                          `{key: speech-model-remove-whisper-small-multilingual}`
        #   speech-runtime-install asserts `tools-speech-install`, which the panel
        #                          only draws while `!_canRemoveSpeech && !engineInstalled`
        #   voiceover-local        needs a server answering 127.0.0.1:8000, and without
        #                          one fails at step 19 waiting for `Connected`
        #
        # The first two now declare `requires.speech`, the third `requires.local_tts`,
        # and the two assistant journeys `requires.provider` — their last step waits
        # for what a MODEL said, which no sweep can hold constant.
        for name, shape in (
            ("speech-model-manager.json", ("speech", "speech-model")),
            ("speech-runtime-install.json", ("speech", "speech-runtime")),
            ("voiceover-local.json", ("local_tts", None)),
            ("assistant-edit.json", ("provider", None)),
            ("assistant-motion.json", ("provider", None)),
        ):
            with self.subTest(scenario=name):
                payload = json.loads((SCENARIOS / name).read_text(encoding="utf-8"))
                requires = payload.get("requires") or {}
                kind, row = shape
                self.assertIn(
                    kind,
                    requires,
                    f"{name} asserts host state; declare it under requires.{kind} so the "
                    "harness refuses on a host that cannot satisfy it",
                )
                if row is not None:
                    self.assertIn(row, requires["speech"])

    def test_a_speech_precondition_is_answered_from_the_folder_the_app_reads(self) -> None:
        # The harness must agree with the app about where a downloaded model lives,
        # or a precondition would answer about a folder nobody reads. Asserted
        # against `host_platform.dart`'s rule rather than a copy of it.
        module = load()
        root = module.app_data_directory()
        self.assertIsNotNone(root)
        # The folder is spelled per platform and the spellings are NOT the same
        # case-insensitively: macOS and Windows use "Opencut Reinforced" (the app's
        # product name, spaces and all) and Linux uses "opencut-reinforced" (the
        # freedesktop convention). Asserting one of them on every host is how this
        # lane failed on macOS with `'opencut reinforced' != 'opencut-reinforced'`
        # while passing on Debian.
        expected = {
            "darwin": "Opencut Reinforced",
            "win32": "Opencut Reinforced",
        }.get(sys.platform, "opencut-reinforced")
        self.assertEqual(root.name, expected, str(root))
        source = (ROOT / "apps/or_app/lib/support/host_platform.dart").read_text(
            encoding="utf-8"
        )
        self.assertIn("'Opencut Reinforced'", source)
        self.assertIn("'opencut-reinforced'", source)
        self.assertIn("speech-runtime", source)

    def test_a_speech_refusal_names_both_states_and_the_folder(self) -> None:
        module = load()
        mismatch = module.speech_mismatch(
            {"speech-runtime": "absent"}, {"speech-runtime": "installed"}
        )
        self.assertIn("needs speech-runtime to be absent", mismatch)
        self.assertIn("it is installed", mismatch)
        self.assertIn(str(module.app_data_directory()), mismatch)
        self.assertIsNone(
            module.speech_mismatch(
                {"speech-model": "installed"}, {"speech-model": "installed"}
            )
        )

    def test_a_local_speech_server_is_probed_not_assumed(self) -> None:
        module = load()
        # Nothing listens on port 9 (discard); the probe must answer False rather
        # than raise, because a refusal is the whole point.
        self.assertFalse(module.local_tts_answer(9))

    def test_a_run_starts_from_no_starred_effects_and_no_saved_looks(self) -> None:
        # Every run owns its stores under the report directory, but the path is the
        # same on every run and nothing cleared it, so a SECOND run of the same
        # scenario began with the first run's state: `effect-favourites` asserts no
        # FAVOURITES group is drawn before a star is pressed and found one, and
        # `effect-preset` found the look it was about to save already there. Both
        # read as product defects in a sweep that ran each scenario twice.
        module = load()
        with tempfile.TemporaryDirectory() as name:
            report = Path(name)
            for folder in ("presets", "usage"):
                (report / folder).mkdir()
                (report / folder / "leftover.json").write_text("{}", encoding="utf-8")
            module.reset_run_stores(report)
            self.assertFalse((report / "presets").exists())
            self.assertFalse((report / "usage").exists())
            # Missing is not an error: the first run of a scenario has neither.
            module.reset_run_stores(report)
            self.assertFalse((report / "usage").exists())

    def test_no_measured_block_times_its_own_settle(self) -> None:
        # A `measure` block times the wall clock of the steps inside it, so an
        # action that settles by default puts the HARNESS's budget in the number.
        # Measured 2026-12-06: `project-open-from-recents` reported p50 1 606 ms
        # because its tap carried no `settle: false` — `_settle()` alone is about
        # 340 ms of pumps — and the same block answers p50 162 ms once the tap
        # stops settling. Four scenarios had the shape, so it is checked here
        # rather than remembered at each site.
        acts = {"tap", "secondary_tap", "shift_tap", "long_press", "drag", "key",
                "enter_text", "scroll", "picker"}
        offenders = []
        for path in sorted(SCENARIOS.glob("*.json")):
            scenario = json.loads(path.read_text(encoding="utf-8"))

            def walk(steps: object) -> None:
                if not isinstance(steps, list):
                    return
                for step in steps:
                    if not isinstance(step, dict):
                        continue
                    if step.get("op") == "measure":
                        for inner in step.get("steps") or []:
                            if (isinstance(inner, dict)
                                    and inner.get("op") in acts
                                    and inner.get("settle") is not False):
                                offenders.append(
                                    f"{path.name}: {step.get('name')} "
                                    f"{inner.get('op')} settles")
                        continue
                    walk(step.get("steps"))

            walk(scenario.get("steps"))
        self.assertEqual(
            offenders, [],
            "a measured step that settles times the harness, not the app; "
            f"add \"settle\": false: {offenders}")

    def test_scroll_until_looks_for_rows_the_viewport_has_not_built_yet(self) -> None:
        # A long list builds a row and then scrolls it out again, so a loop that
        # only looked for a VISIBLE row walked past the one it wanted: measured
        # 2026-12-05 in `video-clip-audio`, where the inspector built
        # `inspector-audio-gain_db` at 8 500 px of a 9 451 px list and the step
        # failed `scroll_until: no widget matched` on every host. `scroll_until`
        # now asks for the row whether or not it is on screen, and reveals it
        # afterwards. The property is the ARGUMENT, not the finder's behaviour,
        # because the runner is a Dart test this suite cannot mount.
        source = (ROOT / "apps" / "or_app" / "integration_test"
                  / "or_ui_scenario_test.dart").read_text(encoding="utf-8")
        start = source.index("      case 'scroll_until':")
        end = source.index("      case 'measure':", start)
        case = source[start:end]
        self.assertIn("_requireFinder(step, skipOffstage: false)", case,
                      "scroll_until only sees rows the viewport has on screen")
        self.assertIn("await _scrollIntoView(target)", case,
                      "scroll_until must reveal the row it found for the next step")
        self.assertIn("skipOffstage: skipOffstage", source,
                      "the finder must be able to look past the viewport at all")

    def test_every_runner_names_the_step_that_failed(self) -> None:
        # The transcript holds the failing step and its detail, and the macOS
        # runner always said so. Linux and Windows printed
        #   "the scenario runner exited 1: Test failed. See exception logs above."
        # instead -- naming the harness and nothing about the app, on the host every
        # sweep runs on. Called directly: the alternative is a 40-second Xvfb run
        # per host to observe a string.
        module = load()

        class Completed:
            returncode = 1
            stdout = "  00:08 +0 -1: Some tests failed.\n"
            stderr = ""

        steps = [
            {"index": 0, "op": "tap", "status": "ok"},
            {"index": 9, "op": "expect_text", "status": "not_found",
             "selector": {"text": "Choose a file and run\u2026"},
             "detail": "no visible text \"Choose a file and run\u2026\""},
        ]
        for target in ("linux", "macos", "windows"):
            with self.subTest(target=target):
                reason = module.failure_reason(steps, Completed(), target)
                self.assertIn("step 9 (expect_text) not_found", reason)
                self.assertIn("no visible text", reason)
                self.assertNotIn("See exception logs above", reason)

    def test_a_step_that_ran_out_of_time_names_itself(self) -> None:
        # A timeout used to be the one failure the report could not name. The
        # transcript row was still `ok` -- `_executeStep` never returns when its
        # own deadline passes -- so `failure_reason` found no failing step, fell
        # through to the log tail, and the verdict became
        #   `OR UI scenario "echo-clip-scale300" failed: null`
        # while the teardown's `'_pendingFrame == null': is not true` stood in for
        # the reason. Three fixes hold this: the runner writes its timeout row,
        # `failure_reason` reads it, and a step with no selector prints no `None`.
        module = load()

        class Completed:
            returncode = 1
            stdout = "  00:53 +0 -1: Some tests failed.\n"
            stderr = ""

        steps = [
            {"index": 0, "op": "tap", "status": "ok"},
            {"index": 1, "op": "pump", "status": "timeout",
             "detail": "timed out after 48000 ms"},
        ]
        reason = module.failure_reason(steps, Completed(), "linux")
        self.assertIn("step 1 (pump) timeout: timed out after 48000 ms", reason)
        self.assertNotIn("None", reason)
        self.assertNotIn("runner exited", reason)

        # And a timed-out step that DID have a selector still names it.
        steps[1] = {
            "index": 1, "op": "scroll_until", "status": "timeout",
            "selector": {"key": "inspector-echo-toggle"},
            "detail": "timed out after 48000 ms (selector {key: inspector-echo-toggle})",
        }
        reason = module.failure_reason(steps, Completed(), "linux")
        self.assertIn("step 1 (scroll_until) timeout:", reason)
        self.assertIn("inspector-echo-toggle", reason)

    def test_a_run_with_no_transcript_still_reports_the_log_tail(self) -> None:
        # The other half: an app that died before the first step writes no step at
        # all, and the answer must still be the log rather than an empty sentence.
        module = load()

        class Completed:
            returncode = 173
            stdout = "one\ntwo\n"
            stderr = "lost connection to device\n"

        reason = module.failure_reason([], Completed(), "linux")
        self.assertEqual(reason, "the linux runner exited 173: one | two | lost connection to device")

    def test_a_companion_precondition_is_declared_and_checked(self) -> None:
        # `companion-tools-catalog` and `companion-install-uninstall` assert that glTF
        # is NOT installed, and `companion-lottie-run` starts the Lottie job. On a host
        # set up differently they FAIL at the first control that depends on it:
        #   step 19 (expect) not_found: {'key': 'companion-tool-gltf-setup'}
        # which is a true statement about the machine and reads as a product defect.
        # The `precondition` prose they carried was enforced by nothing, which is the
        # same shape as `hosts` before `require_supported_host` existed.
        module = load()
        for name, wanted in {
            "companion-tools-catalog.json": {"gltf": "missing"},
            "companion-install-uninstall.json": {"gltf": "missing"},
            "companion-lottie-run.json": {"lottie": "ready"},
        }.items():
            with self.subTest(scenario=name):
                payload = module.load_scenario(SCENARIOS / name)
                self.assertEqual(payload.get("requires", {}).get("companion"), wanted)

        # The refusal names the tool, the state wanted, the state found and the folder.
        mismatch = module.companion_mismatch({"gltf": "missing"}, {"gltf": "ready"})
        self.assertIn("needs gltf to be missing, and it is ready", mismatch)
        self.assertIsNone(module.companion_mismatch({"gltf": "missing"}, {"gltf": "missing"}))
        # A tool the listing omits counts as missing, not as an unknown third state.
        self.assertIsNone(module.companion_mismatch({"lottie": "missing"}, {}))
        self.assertIsNotNone(module.companion_mismatch({"lottie": "ready"}, {}))

    def test_a_companion_precondition_that_is_met_does_not_refuse(self) -> None:
        module = load()
        module.companion_states = lambda: {"gltf": "missing", "lottie": "ready"}
        module.require_companion_state(
            {"requires": {"companion": {"gltf": "missing"}}}
        )
        with self.assertRaises(module.Blocked) as refused:
            module.require_companion_state(
                {"requires": {"companion": {"gltf": "ready"}}}
            )
        self.assertIn("needs gltf to be ready", refused.exception.reason)
        self.assertIn("OR_COMPANION_ROOT", refused.exception.settle)

    def test_the_wrong_selector_control_is_the_documented_negative_case(self) -> None:
        path = SCENARIOS / "wrong-selector.json"
        payload = json.loads(path.read_text(encoding="utf-8"))
        self.assertIn("python3 scripts/or_ui.py run scripts/ui_scenarios/wrong-selector.json",
                      payload["description"])
        labels = [step.get("selector", {}).get("label") for step in payload["steps"]]
        self.assertTrue(any(label and "Export the final cut" in label for label in labels),
                        "the negative control no longer names an impossible control")


class SweepCase(unittest.TestCase):
    """The sweep is the only thing that runs every lane, so its rules are checked.

    Four of them were learned by hand: provenance sidecars in the fixture
    directory are data rather than scenarios; two lanes started together answer
    BLOCKED out of the shared native lock, which is the queue and never a
    verdict; an interrupted three-hour pass has to resume without carrying a
    BLOCKED forward as coverage; and the negative control's FAIL is the result it
    exists to produce, so counting it as a defect would make a healthy sweep
    report one failure and a broken harness report none.
    """

    def setUp(self) -> None:
        self.module = load()
        self.requests: list[list[str]] = []

    def test_a_provenance_sidecar_is_not_a_scenario(self) -> None:
        names = [path.name for path in self.module.sweep_scenarios()]
        self.assertTrue(names, "the sweep found no scenarios at all")
        self.assertEqual(
            [name for name in names if name.endswith(".orprovenance.json")], [],
            "a provenance record sits beside the media it describes; a sweep that "
            "runs it reports `has no steps` as a failure of the app",
        )
        self.assertIn("editor-journey.json", names)
        self.assertEqual(names, sorted(names), "the order must be stable to resume")

    def test_the_negative_control_is_named_by_the_scenario(self) -> None:
        by_name = {path.name: path for path in self.module.sweep_scenarios()}
        self.assertTrue(
            self.module.is_negative_control(by_name["wrong-selector.json"]),
            "wrong-selector must mark itself, or a sweep counts its failure as a defect",
        )
        self.assertFalse(self.module.is_negative_control(by_name["editor-journey.json"]))

    def test_a_tally_line_is_read_back_the_way_it_is_written(self) -> None:
        self.assertEqual(
            self.module.sweep_verdict("editor-journey :: PASS :: 85s :: RESULT: OR_UI=PASS"),
            "PASS",
        )
        self.assertEqual(self.module.sweep_verdict("x :: BLOCKED :: 0s :: y"), "BLOCKED")
        self.assertIsNone(self.module.sweep_verdict("not a tally line"))
        self.assertIsNone(self.module.sweep_verdict(""))

    def _run(self, lines: list[str], answers: list[str],
             lane: str = "fake-lane", negative: bool = False) -> tuple[int, str]:
        """Runs the sweep against a fake harness and returns its exit code and log."""
        directory = tempfile.mkdtemp(prefix="or-sweep-")
        self.addCleanup(shutil.rmtree, directory, True)
        log = Path(directory) / "sweep.log"
        log.write_text("".join(line + "\n" for line in lines), encoding="utf-8")
        scenario = Path(directory) / f"{lane}.json"
        payload = {"name": lane, "steps": [{"op": "expect", "key": "home-new-project"}]}
        if negative:
            payload["negative_control"] = True
        scenario.write_text(json.dumps(payload), encoding="utf-8")
        calls: list[list[str]] = []

        def fake_run(command, **kwargs):
            calls.append(list(command))
            answer = answers[len(calls) - 1]
            return subprocess.CompletedProcess(command, 0, stdout=answer + "\n", stderr="")

        args = argparse.Namespace(
            target="linux",
            report_dir=directory,
            viewport="1280x800",
            only=[],
            log=str(log),
            timeout=5,
        )
        with mock.patch.object(self.module, "sweep_scenarios", lambda: [scenario]), \
                mock.patch.object(self.module.subprocess, "run", fake_run):
            code = self.module.run_sweep(args)
        self.requests = calls
        return code, log.read_text(encoding="utf-8")

    def test_a_lane_already_passed_is_not_run_again(self) -> None:
        code, log = self._run(["fake-lane :: PASS :: 85s :: RESULT: OR_UI=PASS"], [])
        self.assertEqual(self.requests, [], "a passed lane must not be re-run")
        self.assertEqual(code, 0)
        self.assertIn("1 already answered", log)

    def test_a_recorded_failure_is_run_again(self) -> None:
        code, _ = self._run(
            ["fake-lane :: FAIL :: 12s :: boom"], ["RESULT: OR_UI=PASS"]
        )
        self.assertEqual(len(self.requests), 1, "a recorded FAIL is re-measured")
        self.assertEqual(code, 0)

    def test_a_recorded_blocked_lane_is_run_again(self) -> None:
        # BLOCKED was never a verdict: it names the queue. A sweep that skipped it
        # on the next pass would carry "somebody else held the lock" forward as if
        # it were coverage, which is how two of this repository's sweeps reported a
        # hundred lanes as fine without running them.
        code, log = self._run(
            ["fake-lane :: BLOCKED :: 0s :: the lock was held"], ["RESULT: OR_UI=PASS"]
        )
        self.assertEqual(len(self.requests), 1, "a recorded BLOCKED is re-measured")
        self.assertIn("1 PASS", log)
        self.assertEqual(code, 0)

    def test_a_failed_lane_fails_the_sweep_and_a_blocked_one_does_not(self) -> None:
        code, log = self._run([], ["RESULT: OR_UI=BLOCKED"])
        self.assertEqual(code, 0, "BLOCKED is the queue, not the product")
        self.assertIn("0 PASS, 0 FAIL, 1 BLOCKED", log)
        code, log = self._run([], ["step 4 failed"])
        self.assertEqual(code, 1)
        self.assertIn("1 FAIL", log)

    def test_the_negative_control_failing_is_the_result_it_exists_for(self) -> None:
        # `wrong-selector` names a control the app does not have and asserts the
        # harness says so. Counted as a plain FAIL, a healthy sweep always reports
        # one failure and a broken harness reports none — the tally would be
        # exactly backwards.
        code, log = self._run(
            [], ["step 1 (tap) not_found: {...}"], lane="negative", negative=True
        )
        self.assertEqual(code, 0, "the negative control failing is not a defect")
        self.assertIn("1 expected-fail", log)

    def test_a_run_that_never_reached_a_step_is_not_the_control_s_failure(self) -> None:
        # The negative control's expected failure is a STEP that reported `not_found`.
        # A run the host killed before the first step — the app cannot load its bridge,
        # the runner fails in `setUpAll` — is the host's failure, not the control's, and
        # counting it as the expected one is a green hygiene lane on a host where no
        # scenario ran. Measured on Debian 2026-12-10.
        code, log = self._run(
            [],
            [
                "the linux runner exited 1: package:or_app_bridge/src/rust/"
                "frb_generated.dart 46:20 RustLib.init | Failing tests: (setUpAll)"
            ],
            lane="negative",
            negative=True,
        )
        self.assertEqual(
            code,
            1,
            "a lane that never reached a step must fail the sweep, whatever it is",
        )
        self.assertIn("1 FAIL", log)
        self.assertIn("never reached a step", log)

    def test_the_negative_control_passing_fails_the_sweep(self) -> None:
        code, log = self._run(
            [], ["RESULT: OR_UI=PASS"], lane="negative", negative=True
        )
        self.assertEqual(code, 1, "a harness that accepts a missing control is broken")
        self.assertIn("1 FAIL", log)

    def test_one_lane_at_a_time(self) -> None:
        # Every invocation is a `run` of one scenario, started and awaited inside
        # the loop: nothing here can overwrite the shared native lock, and the
        # lanes that answered BLOCKED in a hand-rolled sweep cannot reappear.
        _, _ = self._run([], ["RESULT: OR_UI=PASS"])
        self.assertTrue(self.requests)
        for command in self.requests:
            self.assertIn("run", command)
            self.assertEqual(command.count("--target"), 1)


if __name__ == "__main__":
    sys.exit(0 if unittest.main(exit=False).result.wasSuccessful() else 1)
