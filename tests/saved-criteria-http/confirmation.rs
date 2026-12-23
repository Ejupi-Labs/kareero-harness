fn confirm_ordinary(service: &VacancyService, input: ReviewInput) -> Result<ReadOutcome, VacancyError> {
    tauri::async_runtime::block_on(service.confirm(input))
}

fn assert_confirmed_search(caller: &Caller, review_id: &str, observed: &counted_http::Debit) {
    let settled = counted_http::settled_debit(caller, review_id).unwrap();
    assert!(settled == *observed, "settled debit differs from the HTTP reservation");
    assert_eq!(count(caller), 1);
}
