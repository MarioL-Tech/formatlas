//! Non-graphical checks at the tab's file-job boundary.
use super::*;
use step::LengthUnit;

pub(crate) fn load(path: &Path) -> loaders::LoadResult<Loaded> {
    let path = path.canonicalize().unwrap();
    let before = std::fs::read(&path).unwrap();
    let job = Formatlas::load_file(
        &egui::Context::default(),
        path.clone(),
        kind(&path).unwrap(),
    );
    let result = job.wait();
    assert!(std::fs::read(path).unwrap() == before, "source changed");
    result
}

#[test]
#[ignore = "requires formatlas-step-mesh"]
fn closing_a_tab_before_native_import_cancels_the_uncached_request() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assembly.step");
    let bytes = std::fs::read("tests/fixtures/nested.step").unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let source = path.clone();
    let (release, wait) = std::sync::mpsc::channel();
    let (tx, rx) = std::sync::mpsc::channel();
    let job = Job::file(&egui::Context::default(), true, move |stdin| {
        wait.recv().unwrap();
        let result = step::open_tab(&source, step::Format::Step, stdin);
        tx.send(result.is_err()).unwrap();
        Ok(())
    });
    drop(job);
    release.send(()).unwrap();
    assert!(rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap());
    let Loaded::Model(CadMesh::Step(mesh), _) = load(&path).unwrap() else {
        panic!("fresh tab failed");
    };
    assert_eq!(mesh.components.len(), 7);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
#[ignore = "requires formatlas-step-mesh"]
fn original_and_saved_shapes_have_different_measurement_and_export_rights() {
    let dir = tempfile::tempdir().unwrap();
    for (fixture, alias, rows, label) in [
        ("hole-spacing.iges", "plate.IgS", 0, "IGES surfaces"),
        (
            "placements.FCStd",
            "parts.fCsTd",
            4,
            "FreeCAD · Saved shape preview",
        ),
    ] {
        let path = dir.path().join(alias);
        std::fs::copy(Path::new("tests/fixtures").join(fixture), &path).unwrap();
        let Loaded::Model(CadMesh::Step(mesh), description) = load(&path).unwrap() else {
            panic!("expected indexed geometry for {fixture}");
        };
        assert_eq!(description, label);
        assert_eq!(mesh.components.len(), rows);
        assert_eq!(mesh.length_unit, LengthUnit::Millimeters);
        if rows == 0 {
            let source = mesh.measure_source.as_ref().unwrap();
            assert!(source.format == step::Format::Iges);
            assert_eq!(source.path, path.canonicalize().unwrap());
            source.verify().unwrap();
            let [lo, hi] = mesh.display_bounds;
            let size = (hi - lo).as_dvec3() * mesh.units_per_normalized;
            assert!(size.abs_diff_eq(glam::DVec3::new(20., 14., 6.), 1e-4));
        } else {
            assert!(mesh.measure_source.is_none());
            assert_eq!(mesh.indices.len(), 36 * 3);
        }
        let mut tab = Tab {
            path,
            view: View::Model(Box::new(Model::new(CadMesh::Step(mesh), description))),
            group: None,
        };
        assert_eq!(tab.can_export(), rows > 0);
        tab.request_export();
        assert!(!tab.can_export());
        assert!(!tab.dirty());
    }
}

#[test]
#[ignore = "requires formatlas-step-mesh"]
fn step_and_brep_measure_the_original_but_not_the_freecad_preview() {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = Path::new("tests/fixtures");
    let archive_path = fixtures.join("box.FCStd");
    let brep = dir.path().join("extracted.BrEp");
    {
        // Use the fixture's known member directly, independent of Formatlas's
        // FreeCAD extraction, visibility and placement code.
        let mut archive =
            zip::ZipArchive::new(std::fs::File::open(&archive_path).unwrap()).unwrap();
        std::io::copy(
            &mut archive.by_name("Box.Shape.brp").unwrap(),
            &mut std::fs::File::create(&brep).unwrap(),
        )
        .unwrap();
    }
    let step = dir.path().join("original.StP");
    std::fs::copy(fixtures.join("box.step"), &step).unwrap();
    let ctx = egui::Context::default();
    for (path, format, description, unit, size, reading) in [
        (
            step,
            step::Format::Step,
            "STEP surfaces",
            LengthUnit::Millimeters,
            [20., 10., 6.],
            "X 20 × Y 10 × Z 6 mm",
        ),
        (
            brep,
            step::Format::Brep,
            "BREP surfaces",
            LengthUnit::Source,
            [10., 20., 30.],
            "X 10 × Y 20 × Z 30 source units",
        ),
    ] {
        let Loaded::Model(CadMesh::Step(mesh), label) = load(&path).unwrap() else {
            panic!("expected indexed geometry for {description}");
        };
        assert_eq!(label, description);
        assert_eq!(mesh.length_unit, unit);
        assert_eq!(mesh.indices.len(), 12 * 3);
        let [lo, hi] = mesh.display_bounds;
        let extents = (hi - lo).as_dvec3() * mesh.units_per_normalized;
        assert!(extents.abs_diff_eq(glam::DVec3::from_array(size), 1e-4));
        let source = mesh.measure_source.unwrap();
        assert!(source.format == format);
        assert_eq!(source.path, path.canonicalize().unwrap());
        assert_eq!(source.scale, mesh.units_per_normalized);
        let dimensions = crate::dimensions::Dimensions::default();
        let bounds = || {
            dimensions
                .component_properties(&ctx, &source, unit, String::new())
                .wait()
        };
        assert_eq!(bounds().unwrap(), reading);
        std::fs::write(&path, b"replacement").unwrap();
        assert_eq!(
            bounds().unwrap_err(),
            "The CAD file changed. Reopen it before measuring."
        );
    }

    let Loaded::Model(CadMesh::Step(preview), label) = load(&archive_path).unwrap() else {
        panic!("expected the saved FreeCAD box");
    };
    assert_eq!(label, "FreeCAD · Saved shape preview");
    assert_eq!(preview.indices.len(), 12 * 3);
    assert_eq!(preview.length_unit, LengthUnit::Millimeters);
    let [lo, hi] = preview.display_bounds;
    let extents = (hi - lo).as_dvec3() * preview.units_per_normalized;
    assert!(extents.abs_diff_eq(glam::DVec3::new(10., 20., 30.), 1e-4));
    assert!(preview.measure_source.is_none());
}

#[test]
fn standalone_triangle_jobs_keep_units_and_embedded_gltf_axes() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use glam::{DVec3, Vec3};

    let dir = tempfile::tempdir().unwrap();
    let obj = dir.path().join("local.ObJ");
    std::fs::write(&obj, b"v 0 0 0\nv 2 0 0\nv 0 3 0\nf 1 2 3\n").unwrap();
    let stl = dir.path().join("local.sTl");
    std::fs::write(&stl, b"solid local\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 2 0 0\nvertex 0 3 0\nendloop\nendfacet\nendsolid local\n").unwrap();
    let gltf = dir.path().join("local.glTF");
    let positions: Vec<_> = [0_f32, 0., 0., 2., 0., 0., 0., 3., 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect();
    let mut scene = serde_json::json!({
        "asset": {"version": "2.0"},
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "translation": [7, -3, 11]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "buffers": [{"byteLength": 36, "uri": format!(
            "data:application/octet-stream;base64,{}", STANDARD.encode(&positions)
        )}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3,
                       "type": "VEC3", "min": [0, 0, 0], "max": [2, 3, 0]}]
    });
    std::fs::write(&gltf, serde_json::to_vec(&scene).unwrap()).unwrap();
    let local = [Vec3::ZERO, 2. * Vec3::X, 3. * Vec3::Y];
    let placed = [
        Vec3::new(7., -11., -3.),
        Vec3::new(9., -11., -3.),
        Vec3::new(7., -11., 0.),
    ];
    for (path, description, unit, triangle) in [
        (&obj, "OBJ geometry only", LengthUnit::Source, local),
        (&stl, "STL mesh", LengthUnit::Source, local),
        (&gltf, "glTF · Static mesh only", LengthUnit::Meters, placed),
    ] {
        let Loaded::Model(CadMesh::Triangles(mesh), label) = load(path).unwrap() else {
            panic!("expected triangle geometry for {description}");
        };
        assert_eq!(label, description);
        assert_eq!(mesh.unit, unit);
        assert_eq!(mesh.triangles.as_slice(), &[triangle]);
        let (min, max) = if unit == LengthUnit::Meters {
            (DVec3::new(7., -11., -3.), DVec3::new(9., -11., 0.))
        } else {
            (DVec3::ZERO, DVec3::new(2., 3., 0.))
        };
        assert_eq!((mesh.min, mesh.max), (min, max));
    }

    let sidecar = dir.path().join("coordinates.bin");
    std::fs::write(&sidecar, &positions).unwrap();
    scene["buffers"][0]["uri"] = "coordinates.bin".into();
    std::fs::write(&gltf, serde_json::to_vec(&scene).unwrap()).unwrap();
    assert!(matches!(load(&gltf), Err(error) if error.contains("External buffers are not opened")));
    assert_eq!(std::fs::read(sidecar).unwrap(), positions);
}

#[test]
#[ignore = "requires formatlas-3mf-mesh"]
fn mesh_routes_preserve_source_units_and_required_extensions() {
    for (name, unit, count) in [
        ("offset-boxes.glb", LengthUnit::Meters, 24),
        ("component-build.3mf", LengthUnit::Centimeters, 8),
    ] {
        let Loaded::Model(CadMesh::Triangles(mesh), _) =
            load(&Path::new("tests/fixtures").join(name)).unwrap()
        else {
            panic!("expected triangle geometry for {name}");
        };
        assert_eq!(mesh.unit, unit);
        assert_eq!(mesh.triangles.len(), count);
    }
    assert!(matches!(load(Path::new("tests/fixtures/required.3mf")),
        Err(message) if message.contains("required extension")));
}

#[test]
#[ignore = "requires formatlas-dxf-svg"]
fn drawing_job_retains_measurable_model_space() {
    let Loaded::Dxf(drawing) = load(Path::new("tests/fixtures/dxf-measure.dxf")).unwrap() else {
        panic!("expected a drawing");
    };
    assert!(matches!(drawing.model, Some((_, Some(_)))));
}
