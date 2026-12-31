{ source }: builtins.substring 0 32 (baseNameOf (builtins.unsafeDiscardStringContext "${source}"))
