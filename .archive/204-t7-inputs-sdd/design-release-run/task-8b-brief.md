### Task 8b: Arch and Flatpak consumers

Same pattern for `linux_arch` (pins from `inputs_linux`, predicted tarball identity must equal `linux_tar_input`'s read-back tarball) and `linux_flatpak` (pins from `inputs_flatpak`, Git tree member and runtime record identity from 7.4c). Remove their `environment:` keys and `FORMAT_PIN_NAME` secrets. The Flatpak lane must take the Git tree only from the verified `inputs_flatpak` upload.

