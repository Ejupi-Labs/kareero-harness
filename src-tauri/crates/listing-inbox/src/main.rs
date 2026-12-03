fn main() -> std::process::ExitCode {
    if listing_inbox::host::run().is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
