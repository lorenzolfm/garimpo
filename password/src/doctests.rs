doctest_macros::doctests! {
    hash_built_by_hand: fails E0603,
    hash_made_of_a_password: runs,
    password_displayed: fails E0277,
    password_exposed: runs,
    password_formatted_for_debugging: fails E0277,
    rehashed_built_by_hand: fails E0451,
    weaker_built_by_hand: fails E0451,
}
