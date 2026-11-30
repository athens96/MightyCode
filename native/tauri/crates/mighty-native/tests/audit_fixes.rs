//! Regression tests for audit fixes in mighty-native.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mighty_native::surface::{DialogSpec, DialogSurface, Next, SurfaceModel, Surfaces};
use mighty_native::ui::{Content, El, Kind, TextBlock};
use mighty_native::view::{Place, View};

#[test]
fn dialog_surface_refuses_missing_primary_and_secondary_buttons() {
    let answered = Arc::new(AtomicUsize::new(0));
    let answered_cb = answered.clone();
    let mut spec = DialogSpec::new("Notice", |_ui| {
        Content::El(Box::new(El::new(Kind::TextBlock(TextBlock { text: "Hello".into(), ..TextBlock::default() }))))
    });
    spec.close = Some("OK".into());
    // Neither primary nor secondary is set (`None`).
    let mut dialog = DialogSurface::new(spec, move |_res| {
        answered_cb.fetch_add(1, Ordering::SeqCst);
    });

    assert!(matches!(dialog.button(Some("primary")), Next::Stay));
    assert!(matches!(dialog.button(Some("secondary")), Next::Stay));
    assert_eq!(answered.load(Ordering::SeqCst), 0);
    assert!(matches!(dialog.button(Some("close")), Next::Close));
    assert_eq!(answered.load(Ordering::SeqCst), 1);
}

#[test]
fn surfaces_open_replaces_existing_id_without_leaving_duplicates() {
    struct DummyModel;
    impl SurfaceModel for DummyModel {
        fn view(&mut self, _ui: &mut mighty_native::ui::Ui) -> View {
            View::Dialog {
                title: "t".into(),
                chrome: Default::default(),
                content: Content::El(Box::new(El::new(Kind::TextBlock(TextBlock::default())))),
                buttons: vec![],
                width: None,
                height: None,
            }
        }
    }

    let surfaces = Surfaces::new();
    surfaces.open("setup", Place::Dialog, Box::new(DummyModel));
    surfaces.open("setup", Place::Dialog, Box::new(DummyModel));

    assert!(surfaces.close("setup", |_| {}));
    assert!(!surfaces.contains("setup"), "close must remove the surface completely with no duplicate left behind");
    assert!(!surfaces.close("setup", |_| {}));
}
