const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const roc = b.dependency("roc", .{ .target = target, .optimize = optimize });

    const lib = b.addLibrary(.{
        .name = "roc_lang",
        .linkage = .static,
        .root_module = b.createModule(.{
            .root_source_file = b.path("src/roc_lang.zig"),
            .target = target,
            .optimize = optimize,
            .link_libc = true,
        }),
    });

    inline for (.{
        "compile",
        "lir",
        "eval",
        "check",
        "base",
        "ctx",
        "builtins",
        "roc_target",
        "build_options",
        "backend",
    }) |name| {
        lib.root_module.addImport(name, roc.module(name));
    }

    b.installArtifact(lib);
}
