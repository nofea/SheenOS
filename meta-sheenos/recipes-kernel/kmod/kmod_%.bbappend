# The kernel's modules are zstd-compressed. Without this, depmod can't read their
# dependencies and device aliases, so eudev would find no module to load. The
# defaults (zlib, xz, OpenSSL to print signatures) aren't used by this kernel.
PACKAGECONFIG = "zstd"
