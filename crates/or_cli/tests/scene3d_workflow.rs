use serde_json::Value;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_or"))
        .args(args)
        .output()
        .expect("run or executable")
}

fn run_json(args: &[&str]) -> Value {
    let output = run(args);
    assert!(
        output.status.success(),
        "`or {}` failed: stdout {} / stderr {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("command answered JSON")
}

#[test]
fn assistant_can_author_validate_and_render_a_parametric_scene() {
    let scratch = or_scratch::Scratch::new("cli-scene3d");
    let dir = scratch.path();
    let scene = dir.join("scene.or3d");
    let scene_text = scene.to_str().unwrap();

    run_json(&[
        "3d",
        "scaffold",
        "--preset",
        "sunset-drive",
        "--output",
        scene_text,
        "--json",
    ]);

    // Add a parametric object with a full material and a child hierarchy.
    run_json(&[
        "3d",
        "object-add",
        "--file",
        scene_text,
        "--id",
        "ring",
        "--kind",
        "box",
        "--geometry",
        r#"{"type":"torus","major_radius":1.2,"minor_radius":0.35}"#,
        "--position",
        "0,1.5,2",
        "--material",
        r#"{"base_color":[0.1,0.6,0.9],"metallic":0.8,"roughness":0.2}"#,
        "--json",
    ]);
    run_json(&[
        "3d",
        "object-add",
        "--file",
        scene_text,
        "--id",
        "ring-child",
        "--kind",
        "sphere",
        "--parent",
        "ring",
        "--position",
        "0,0.6,0",
        "--geometry",
        r#"{"type":"sphere","radius":0.3}"#,
        "--json",
    ]);
    run_json(&[
        "3d",
        "object-update",
        "--file",
        scene_text,
        "--id",
        "ring",
        "--position",
        "1.0,1.5,2.0",
        "--scale",
        "1.2",
        "--json",
    ]);
    run_json(&[
        "3d",
        "material-set",
        "--file",
        scene_text,
        "--id",
        "ring",
        "--emissive",
        "0.2,0.1,0.0",
        "--alpha",
        "0.8",
        "--alpha-mode",
        "blend",
        "--double-sided",
        "--json",
    ]);
    run_json(&[
        "3d",
        "camera-set",
        "--file",
        scene_text,
        "--fov",
        "42",
        "--projection",
        "orthographic",
        "--ortho-height",
        "10",
        "--position",
        "2,3,7",
        "--target",
        "0,1.5,2",
        "--json",
    ]);

    let listed = run_json(&["3d", "object-list", "--file", scene_text, "--json"]);
    let objects = listed["objects"].as_array().unwrap();
    let ring = objects.iter().find(|o| o["id"] == "ring").unwrap();
    assert_eq!(ring["geometry_type"], "torus");
    assert_eq!(ring["children"], 1);
    let child = objects.iter().find(|o| o["id"] == "ring-child").unwrap();
    assert_eq!(child["parent"], "ring");

    // Remove the child, leaving the parent ring intact.
    run_json(&[
        "3d",
        "object-remove",
        "--file",
        scene_text,
        "--id",
        "ring-child",
        "--json",
    ]);

    // Import an external model with a uniform scale shorthand.
    let cube = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/gltf-render/or-cube.gltf");
    let imported = run_json(&[
        "3d",
        "import",
        "--file",
        scene_text,
        "--model",
        cube.to_str().unwrap(),
        "--id",
        "cube",
        "--position",
        "0,1.0,2.0",
        "--scale",
        "1.5",
        "--author",
        "Test Author",
        "--license",
        "CC0-1.0",
        "--source-url",
        "https://example.invalid/model.gltf",
        "--attribution",
        "Model by Test Author",
        "--json",
    ]);
    assert_eq!(imported["added"]["model"], "or-cube.gltf");
    assert_eq!(imported["added"]["source"]["author"], "Test Author");
    assert_eq!(imported["added"]["source"]["license"], "CC0-1.0");
    assert_eq!(
        imported["added"]["source"]["attribution"],
        "Model by Test Author"
    );
    assert_eq!(
        imported["added"]["source"]["url"],
        "https://example.invalid/model.gltf"
    );
    let copied = dir.join("or-cube.gltf");
    assert!(copied.is_file(), "import copies the model beside the scene");
    let inspected = run_json(&[
        "3d",
        "inspect-model",
        "--model",
        copied.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(inspected["meshes"], 1);
    assert!(inspected["triangles"].as_u64().unwrap() > 0);
    assert_eq!(inspected["details"]["materials"], 1);

    let inspected_scene = run_json(&["3d", "inspect", "--file", scene_text, "--json"]);
    assert!(inspected_scene["bounds"].is_object());
    assert_eq!(inspected_scene["camera"]["projection"], "orthographic");
    assert_eq!(inspected_scene["camera"]["ortho_height"], 10.0);

    let validated = run_json(&["3d", "validate", "--file", scene_text, "--json"]);
    assert_eq!(validated["valid"], true);
    assert_eq!(validated["complete"], true);
    assert_eq!(validated["objects"], 5);

    let views_dir = dir.join("views");
    let rendered = run_json(&[
        "3d",
        "render-views",
        "--file",
        scene_text,
        "--out-dir",
        views_dir.to_str().unwrap(),
        "--views",
        "front,iso",
        "--width",
        "320",
        "--height",
        "180",
        "--json",
    ]);
    let views = rendered["views"].as_array().unwrap();
    assert_eq!(views.len(), 2);
    for entry in views {
        let path = std::path::PathBuf::from(entry["output"].as_str().unwrap());
        let bytes = std::fs::read(&path).expect("view rendered to disk");
        assert!(bytes.len() > 1000, "PNG should contain a real frame");
    }
}

#[test]
fn importing_a_model_with_a_missing_dependency_is_reported() {
    let scratch = or_scratch::Scratch::new("cli-scene3d-missing");
    let dir = scratch.path();
    let scene = dir.join("scene.or3d");
    let scene_text = scene.to_str().unwrap();
    run_json(&[
        "3d",
        "scaffold",
        "--preset",
        "sunset-drive",
        "--output",
        scene_text,
        "--json",
    ]);
    let model = dir.join("broken.gltf");
    std::fs::write(
        &model,
        serde_json::json!({
            "asset": {"version": "2.0"},
            "buffers": [{"uri": "missing.bin", "byteLength": 4}]
        })
        .to_string(),
    )
    .unwrap();
    let output = run(&[
        "3d",
        "import",
        "--file",
        scene_text,
        "--model",
        model.to_str().unwrap(),
        "--id",
        "broken",
        "--json",
    ]);
    assert!(
        !output.status.success(),
        "import must refuse a model whose dependency is missing"
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["error"]["category"], "scene3d");
}

#[test]
fn component_manifest_validation_and_scene_diff_work_end_to_end() {
    let scratch = or_scratch::Scratch::new("cli-manifest");
    let dir = scratch.path();
    let scene = dir.join("car.or3d");
    let scene_text = scene.to_str().unwrap();
    run_json(&[
        "3d",
        "scaffold",
        "--preset",
        "sunset-drive",
        "--output",
        scene_text,
        "--json",
    ]);
    // Remove the preset objects so the manifest sees only the car assembly.
    for id in ["road", "car", "scenery"] {
        run_json(&[
            "3d",
            "object-remove",
            "--file",
            scene_text,
            "--id",
            id,
            "--json",
        ]);
    }
    run_json(&[
        "3d",
        "object-add",
        "--file",
        scene_text,
        "--id",
        "body",
        "--kind",
        "box",
        "--role",
        "body",
        "--geometry",
        r#"{"type":"box","size":[4.0,0.8,2.0]}"#,
        "--position",
        "0,0.5,0",
        "--material",
        r#"{"base_color":[0.7,0.1,0.1],"metallic":0.5,"roughness":0.3}"#,
        "--json",
    ]);
    for (id, position) in [
        ("wheel-fl", "-1.4,-0.5,0.9"),
        ("wheel-fr", "1.4,-0.5,0.9"),
        ("wheel-rl", "-1.4,-0.5,-0.9"),
        ("wheel-rr", "1.4,-0.5,-0.9"),
    ] {
        run_json(&[
            "3d",
            "object-add",
            "--file",
            scene_text,
            "--id",
            id,
            "--kind",
            "cylinder",
            "--role",
            "wheel",
            "--parent",
            "body",
            "--geometry",
            r#"{"type":"cylinder","radius":0.35,"height":0.2,"segments":24}"#,
            "--position",
            position,
            "--json",
        ]);
    }
    let manifest = dir.join("car.manifest.json");
    std::fs::write(
        &manifest,
        serde_json::json!({
            "format": "or.component-manifest/1",
            "subject": "car",
            "requirements": [
                {
                    "id": "body",
                    "matcher": {"role": "body"},
                    "min_count": 1,
                    "max_count": 1,
                    "required": true,
                    "bounds": {
                        "min_size": [3.0, 0.5, 1.5],
                        "max_size": [6.0, 2.0, 3.0]
                    },
                    "material": {
                        "requires_material": true,
                        "metallic": [0.0, 1.0]
                    }
                },
                {
                    "id": "wheels",
                    "matcher": {"role": "wheel"},
                    "min_count": 4,
                    "max_count": 4,
                    "required": true,
                    "parent": "body",
                    "bounds": {
                        "relative_to": "body",
                        "size_ratio": [0.1, 0.6],
                        "span": {"axis": "x", "min": 2.0, "max": 4.0}
                    }
                }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let report = run_json(&[
        "3d",
        "manifest-validate",
        "--file",
        scene_text,
        "--manifest",
        manifest.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(report["ok"], true, "manifest should pass: {report:#}");
    assert_eq!(report["requirements"][1]["count"], 4);

    let listed = run_json(&["3d", "object-list", "--file", scene_text, "--json"]);
    assert!(
        listed["objects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|object| object["role"] == "wheel"),
        "role must be visible through object-list"
    );

    // Remove one wheel: the manifest must report a structured TOO_FEW error.
    run_json(&[
        "3d",
        "object-remove",
        "--file",
        scene_text,
        "--id",
        "wheel-rr",
        "--json",
    ]);
    let broken = run_json(&[
        "3d",
        "manifest-validate",
        "--file",
        scene_text,
        "--manifest",
        manifest.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(broken["ok"], false);
    assert!(
        broken["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "TOO_FEW")
    );

    // Diff: copy the current broken scene, fix it by moving the body, compare.
    let before = dir.join("before.or3d");
    std::fs::copy(&scene, &before).unwrap();
    run_json(&[
        "3d",
        "object-update",
        "--file",
        scene_text,
        "--id",
        "body",
        "--position",
        "0,1.0,0",
        "--json",
    ]);
    let diff = run_json(&[
        "3d",
        "diff",
        "--before",
        before.to_str().unwrap(),
        "--after",
        scene_text,
        "--json",
    ]);
    assert_eq!(diff["ok"], false);
    let changed = diff["changed"].as_array().unwrap();
    assert!(changed.iter().any(|entry| {
        entry["id"] == "body"
            && entry["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|field| field == "transform")
    }));
    assert!(changed.iter().all(|entry| entry["id"] != "wheel-fl"));
    let same = run_json(&[
        "3d", "diff", "--before", scene_text, "--after", scene_text, "--json",
    ]);
    assert_eq!(same["ok"], true);
}

#[test]
fn assistant_can_plan_shots_preview_storyboard_and_review_continuity() {
    let scratch = or_scratch::Scratch::new("cli-scene3d-directing");
    let dir = scratch.path();
    let scene = dir.join("scene.or3d");
    let scene_text = scene.to_str().unwrap();
    run_json(&[
        "3d",
        "scaffold",
        "--preset",
        "sunset-drive",
        "--output",
        scene_text,
        "--json",
    ]);
    run_json(&[
        "3d",
        "object-add",
        "--file",
        scene_text,
        "--id",
        "beacon",
        "--kind",
        "sphere",
        "--position",
        "0,1.2,2",
        "--geometry",
        r#"{"type":"sphere","radius":0.6,"rings":12,"sectors":16}"#,
        "--material",
        r#"{"base_color":[0.2,0.8,1.0],"emissive":[0.2,0.8,1.0],"emissive_strength":2.0}"#,
        "--json",
    ]);
    let brief = "A short dusk study of a glowing beacon.";
    run_json(&[
        "3d",
        "shot-add",
        "--file",
        scene_text,
        "--id",
        "wide",
        "--title",
        "Wide",
        "--purpose",
        "establish the beacon",
        "--start-ms",
        "0",
        "--end-ms",
        "2000",
        "--move",
        "wide",
        "--subject",
        "beacon",
        "--space",
        "world",
        "--offset",
        "4.5,2.5,7.0",
        "--target-offset",
        "0,0,0",
        "--focus",
        "beacon",
        "--fov",
        "42",
        "--brief",
        brief,
        "--json",
    ]);
    run_json(&[
        "3d",
        "shot-add",
        "--file",
        scene_text,
        "--id",
        "dolly",
        "--title",
        "Dolly",
        "--purpose",
        "push toward the beacon",
        "--start-ms",
        "2000",
        "--end-ms",
        "4000",
        "--move",
        "dolly",
        "--subject",
        "beacon",
        "--space",
        "world",
        "--offset",
        "3.5,2.0,6.0",
        "--offset-end",
        "2.2,1.5,4.2",
        "--target-offset",
        "0,0,0",
        "--focus",
        "beacon",
        "--fov",
        "40",
        "--json",
    ]);
    run_json(&[
        "3d",
        "shot-add",
        "--file",
        scene_text,
        "--id",
        "orbit",
        "--title",
        "Orbit",
        "--purpose",
        "orbit the beacon",
        "--start-ms",
        "4000",
        "--end-ms",
        "6000",
        "--move",
        "orbit",
        "--subject",
        "beacon",
        "--space",
        "world",
        "--radius",
        "5.5",
        "--height",
        "2.2",
        "--angle-start",
        "10",
        "--angle-end",
        "90",
        "--target-offset",
        "0,0,0",
        "--focus",
        "beacon",
        "--fov",
        "40",
        "--json",
    ]);
    run_json(&[
        "3d",
        "shot-add",
        "--file",
        scene_text,
        "--id",
        "tilt",
        "--title",
        "Tilt",
        "--purpose",
        "tilt up to the beacon",
        "--start-ms",
        "6000",
        "--end-ms",
        "8000",
        "--move",
        "tilt",
        "--subject",
        "beacon",
        "--space",
        "world",
        "--position",
        "4.0,2.0,7.0",
        "--target-offset",
        "0,0,0",
        "--target-height-start",
        "-0.6",
        "--target-height-end",
        "0.6",
        "--focus",
        "beacon",
        "--fov",
        "42",
        "--json",
    ]);

    let listed = run_json(&["3d", "shot-list", "--file", scene_text, "--json"]);
    assert_eq!(listed["shots_declared"], true);
    let shots = listed["shots"].as_array().unwrap();
    assert_eq!(shots.len(), 4);
    assert_eq!(shots[0]["id"], "wide");
    assert_eq!(shots[0]["camera_motion"], "wide");
    assert_eq!(shots[1]["cut_from_previous"], true);
    assert_eq!(shots[3]["camera_motion"], "tilt");
    assert!(listed["gaps"].as_array().unwrap().is_empty());

    let stored: Value =
        serde_json::from_slice(&std::fs::read(&scene).expect("scene readable")).unwrap();
    assert_eq!(stored["brief"], brief);
    assert_eq!(stored["shots"].as_array().unwrap().len(), 4);

    let sheet_dir = dir.join("sheet");
    let sheet = run_json(&[
        "3d",
        "preview-sheet",
        "--file",
        scene_text,
        "--out-dir",
        sheet_dir.to_str().unwrap(),
        "--width",
        "192",
        "--height",
        "108",
        "--samples",
        "3",
        "--json",
    ]);
    assert_eq!(sheet["frames"].as_array().unwrap().len(), 12);
    let contact_path = std::path::PathBuf::from(sheet["contact_sheet"].as_str().unwrap());
    assert!(contact_path.is_file());
    assert!(std::fs::metadata(&contact_path).unwrap().len() > 2000);

    let report_path = dir.join("review.json");
    let review = run_json(&[
        "3d",
        "review",
        "--file",
        scene_text,
        "--width",
        "192",
        "--height",
        "108",
        "--out",
        report_path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(review["format"], "or.scene3d-review/1");
    assert_eq!(review["ok"], true);
    assert_eq!(review["shots"].as_array().unwrap().len(), 4);
    assert_eq!(review["error_count"], 0);
    assert!(review["continuity"]["cuts"].as_array().unwrap().len() == 3);
    assert!(report_path.is_file());
}
