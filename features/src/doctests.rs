doctest_macros::doctests! {
    cron_scheduled_by_hand: fails E0451,
    send_on_a_read_connection: fails E0308,
    send_on_a_write_connection: runs,
    session_token_built_by_hand: fails E0603,
    session_token_displayed: fails E0277,
    session_token_formatted_for_debugging: fails E0277,
    session_token_read_back: runs,
}
