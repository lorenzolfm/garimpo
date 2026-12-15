doctest_macros::doctests! {
    closer_cannot_be_cloned: fails E0277,
    database_cannot_acquire: fails E0599,
    database_cannot_close: fails E0599,
    pool_name_in_kebab_case: runs,
    pool_name_not_in_kebab_case: fails E0080,
}
