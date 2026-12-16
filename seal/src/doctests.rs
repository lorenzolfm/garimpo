doctest_macros::doctests! {
    bytes_sealed_as_a_class: runs,
    bytes_sealed_without_a_class: fails E0603,
    ciphertext_built_by_hand: fails E0603,
    key_displayed: fails E0277,
    key_formatted_for_debugging: fails E0277,
    key_moved: runs,
    tuple_sealed_into_its_classes: runs,
    tuple_sealed_into_swapped_classes: fails E0308,
}
