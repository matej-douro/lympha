//! C ABI over Roc's in-process embedding API.

const std = @import("std");
const build_options = @import("build_options");
const compile = @import("compile");
const eval = @import("eval");
const roc_target = @import("roc_target");
const CoreCtx = @import("ctx").CoreCtx;

const Coordinator = compile.coordinator.Coordinator;
const Allocator = std.mem.Allocator;
const gpa = std.heap.c_allocator;

pub const Status = enum(c_int) {
    ok = 0,
    compile_errors = 1,
    not_prepared = 2,
    entrypoint_not_found = 3,
    crash = 4,
    runtime_error = 5,
    out_of_memory = 6,
    invalid_argument = 7,
    internal_error = 8,
    unsupported = 9,
};

const Session = struct {
    arena: std.heap.ArenaAllocator,
    io_threaded: std.Io.Threaded,
    builtin_modules: eval.BuiltinModules,
    coordinator: Coordinator,
    diagnostics: []u8,
    errors: u32,
    warnings: u32,
};

export const ABI_VERSION: u32 = 1;

export fn roc_lang_abi_version() callconv(.c) u32 {
    return ABI_VERSION;
}

export fn roc_lang_compatibility_id() callconv(.c) [*]const u8 {
    return build_options.compiler_compatibility_id.ptr;
}

export fn roc_lang_compatibility_id_len() callconv(.c) usize {
    return build_options.compiler_compatibility_id.len;
}

export fn roc_lang_session_new(
    app_path: ?[*:0]const u8,
    out_session: ?*?*Session,
) callconv(.c) Status {
    const out = out_session orelse return .invalid_argument;
    out.* = null;
    const path_z = app_path orelse return .invalid_argument;
    const path = std.mem.span(path_z);
    if (path.len == 0) return .invalid_argument;

    const session = createSession(path) catch |err| return statusFromError(err);
    out.* = session;
    return if (session.errors > 0) .compile_errors else .ok;
}

fn createSession(app_path: []const u8) !*Session {
    const session = try gpa.create(Session);
    session.* = .{
        .arena = std.heap.ArenaAllocator.init(gpa),
        .io_threaded = .init_single_threaded,
        .builtin_modules = undefined,
        .coordinator = undefined,
        .diagnostics = &.{},
        .errors = 0,
        .warnings = 0,
    };

    errdefer {
        if (session.diagnostics.len > 0) gpa.free(session.diagnostics);
        session.arena.deinit();
        session.io_threaded.deinit();
        gpa.destroy(session);
    }

    const io = session.io_threaded.io();
    session.builtin_modules = try eval.BuiltinModules.init(gpa, io);
    errdefer session.builtin_modules.deinit();

    session.coordinator = try Coordinator.init(
        gpa,
        .single_threaded,
        1,
        roc_target.RocTarget.detectNative(),
        &session.builtin_modules,
        build_options.compiler_compatibility_id,
        null,
        CoreCtx.default(gpa, session.arena.allocator(), io),
        .lss,
    );
    errdefer session.coordinator.deinit();

    session.coordinator.enable_hosted_transform = true;
    try session.coordinator.start();
    try session.coordinator.discoverAppFromPath(session.arena.allocator(), .{ .entry_path = app_path });
    try session.coordinator.coordinatorLoop();
    try refreshDiagnostics(session);
    return session;
}

fn refreshDiagnostics(session: *Session) !void {
    if (session.diagnostics.len > 0) {
        gpa.free(session.diagnostics);
        session.diagnostics = &.{};
    }

    var out = std.Io.Writer.Allocating.init(gpa);
    defer out.deinit();

    var errors: u32 = 0;
    var warnings: u32 = 0;
    var first = true;
    var it = session.coordinator.iterReports();
    while (it.next()) |entry| {
        const is_error = entry.report.severity.isError();
        if (is_error) errors += 1 else warnings += 1;
        if (!first) try out.writer.writeByte('\n');
        first = false;
        try out.writer.print("{s}: {s} ({s}.{s})", .{
            if (is_error) "error" else "warning",
            entry.report.title,
            entry.package_name,
            entry.module_name,
        });
    }

    session.diagnostics = try out.toOwnedSlice();
    session.errors = errors;
    session.warnings = warnings;
}

export fn roc_lang_session_free(session: ?*Session) callconv(.c) void {
    const s = session orelse return;
    session_free_inner(s);
}

fn session_free_inner(session: *Session) void {
    session.coordinator.deinit();
    session.builtin_modules.deinit();
    if (session.diagnostics.len > 0) gpa.free(session.diagnostics);
    session.arena.deinit();
    session.io_threaded.deinit();
    gpa.destroy(session);
}

export fn roc_lang_session_diagnostics(
    session: ?*const Session,
    out_ptr: ?*?[*]const u8,
    out_len: ?*usize,
) callconv(.c) Status {
    const s = session orelse return .invalid_argument;
    const ptr_out = out_ptr orelse return .invalid_argument;
    const len_out = out_len orelse return .invalid_argument;
    ptr_out.* = s.diagnostics.ptr;
    len_out.* = s.diagnostics.len;
    return .ok;
}

export fn roc_lang_session_error_count(session: ?*const Session) callconv(.c) u32 {
    const s = session orelse return 0;
    return s.errors;
}

export fn roc_lang_session_warning_count(session: ?*const Session) callconv(.c) u32 {
    const s = session orelse return 0;
    return s.warnings;
}

fn statusFromError(err: anyerror) Status {
    return switch (err) {
        error.OutOfMemory => .out_of_memory,
        error.EntrypointNotFound => .entrypoint_not_found,
        error.Crash => .crash,
        error.RuntimeError, error.ExpectErr, error.DivisionByZero => .runtime_error,
        error.UnsupportedHostedFunction, error.InvalidHostedFunctionSignature => .unsupported,
        else => .internal_error,
    };
}
