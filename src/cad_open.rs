//! Non-graphical checks at the tab's file-job boundary.
use super::*;
use step::LengthUnit;

fn load(path: &Path) -> loaders::LoadResult<Loaded> {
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
