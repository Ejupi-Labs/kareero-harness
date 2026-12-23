use super::*;

fn active(root: &Path) -> ActiveView {
    ActiveView {
        applicant: Uuid::new_v4(),
        generation: Uuid::new_v4(),
        window: "main".into(),
        root: root.into(),
        profile: (1, 2),
    }
}

#[test]
fn replacing_the_native_page_discards_every_previous_view_and_retired_review() {
    let views = Presentations::default();
    let root = Path::new("profile");
    let original_page = views.page().unwrap();
    views.set_active(Some(active(root))).unwrap();
    let old_generation = views.generation(root, "main").unwrap().unwrap();
    let review = Uuid::new_v4();
    views
        .retire_for_page("main", original_page, review)
        .unwrap();
    assert!(
        views
            .current
            .lock()
            .unwrap()
            .retired_reviews
            .contains(&review)
    );

    views.page_replaced();
    assert_ne!(views.page().unwrap(), original_page);
    assert_eq!(views.generation(root, "main").unwrap(), None);
    let current = views.current.lock().unwrap();
    assert!(current.retired_reviews.is_empty());
    assert!(current.preclaim.is_empty());
    assert!(current.review.is_none());
    assert!(current.shown.is_none());
    drop(current);

    views.set_active(Some(active(root))).unwrap();
    assert_ne!(
        views.generation(root, "main").unwrap(),
        Some(old_generation)
    );
}

#[test]
fn an_old_page_cannot_retire_a_review_in_the_replacement_document() {
    let views = Presentations::default();
    let root = Path::new("profile");
    let old_page = views.page().unwrap();
    views.set_active(Some(active(root))).unwrap();
    views.page_replaced();
    let page = views.page().unwrap();
    views.set_active(Some(active(root))).unwrap();
    let review = Uuid::new_v4();
    views.current.lock().unwrap().review = Some(review);

    views.retire_for_page("main", old_page, review).unwrap();
    views.retire_for_page("other", page, review).unwrap();
    let current = views.current.lock().unwrap();
    assert_eq!(current.review, Some(review));
    assert!(!current.retired_reviews.contains(&review));
    drop(current);

    views.retire_for_page("main", page, review).unwrap();
    let current = views.current.lock().unwrap();
    assert!(current.review.is_none());
    assert!(current.retired_reviews.contains(&review));
}

#[test]
fn exhausted_review_retirement_drops_the_view_but_keeps_the_native_page() {
    let views = Presentations::default();
    let root = Path::new("profile");
    let page = views.page().unwrap();
    views.set_active(Some(active(root))).unwrap();
    for _ in 0..257 {
        views.retire_for_page("main", page, Uuid::new_v4()).unwrap();
    }

    assert_eq!(views.page().unwrap(), page);
    assert_eq!(views.generation(root, "main").unwrap(), None);
    let current = views.current.lock().unwrap();
    assert!(current.retired_reviews.is_empty());
    assert!(current.shown.is_none());
    assert!(current.preclaim.is_empty());
}
