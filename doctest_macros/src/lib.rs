#[macro_export]
macro_rules! doctests {
    (@kind runs) => {
        ""
    };
    (@kind compiles) => {
        "no_run"
    };
    (@kind fails $code:ident) => {
        core::concat!("compile_fail,", core::stringify!($code))
    };
    ($($name:ident: $kind:ident $($code:ident)?,)+) => {
        $(
            #[cfg(doctest)]
            #[expect(
                non_camel_case_types,
                reason = "doctest item names match snake_case file stems"
            )]
            #[doc = core::concat!(
                "```",
                $crate::doctests!(@kind $kind $($code)?),
                "\n",
                core::include_str!(core::concat!(
                    core::env!("CARGO_MANIFEST_DIR"),
                    "/src/doctests/",
                    core::stringify!($name),
                    ".rs",
                )),
                "\n```",
            )]
            pub struct $name;
        )+
    };
}
