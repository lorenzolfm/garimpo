doctest_macros::doctests! {
    account_built_by_hand: fails E0603,
    code_formatted_for_debugging: fails E0277,
    code_read: runs,
    issuer_built_by_hand: fails E0603,
    issuer_made_in_a_const: runs,
    issuer_with_a_colon_made_in_a_const: fails E0080,
    recovery_code_built_by_hand: fails E0603,
    recovery_code_formatted_for_debugging: fails E0277,
    secret_built_by_hand: fails E0603,
    secret_formatted_for_debugging: fails E0277,
}
