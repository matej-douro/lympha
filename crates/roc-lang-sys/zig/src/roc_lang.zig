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
};

pub const DiagnosticSeverity = enum(c_int) {
    err = 0,
    warning = 1,
};

pub const DiagnosticStr = extern struct {
    ptr: [*]const u8,
    len: usize,
};

pub const Diagnostic = extern struct {
    severity: DiagnosticSeverity,
    title: DiagnosticStr,
    package: DiagnosticStr,
    module: DiagnosticStr,
};

fn diagnosticStr(value: []const u8) DiagnosticStr {
    return .{ .ptr = value.ptr, .len = value.len };
}

comptime {
    if (build_options.compiler_compatibility_id.len != 64) {
        @compileError("Roc compiler compatibility id must be 64 hex characters");
    }
}

/// NUL-terminated Roc compiler compatibility id (64 lowercase hex characters).
export const roc_lang_compatibility_id: [65]u8 = blk: {
    var id: [65]u8 = undefined;
    @memcpy(id[0..64], build_options.compiler_compatibility_id);
    id[64] = 0;
    break :blk id;
};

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
    return if (session.coordinator.hasUserErrors()) .compile_errors else .ok;
}

fn createSession(app_path: []const u8) !*Session {
    const session = try gpa.create(Session);
    session.* = .{
        .arena = std.heap.ArenaAllocator.init(gpa),
        .io_threaded = .init_single_threaded,
        .builtin_modules = undefined,
        .coordinator = undefined,
    };

    errdefer {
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
    return session;
}

export fn roc_lang_session_free(session: ?*Session) callconv(.c) void {
    const s = session orelse return;
    s.coordinator.deinit();
    s.builtin_modules.deinit();
    s.arena.deinit();
    s.io_threaded.deinit();
    gpa.destroy(s);
}

export fn roc_lang_session_visit_diagnostics(
    session: ?*const Session,
    ctx: ?*anyopaque,
    visitor_fn: ?*const fn (?*anyopaque, *const Diagnostic) callconv(.c) void,
) callconv(.c) Status {
    const s = session orelse return .invalid_argument;
    const visit = visitor_fn orelse return .invalid_argument;

    var it = s.coordinator.iterReports();
    while (it.next()) |entry| {
        const report = Diagnostic{
            .severity = if (entry.report.severity.isError()) .err else .warning,
            .title = diagnosticStr(entry.report.title),
            .package = diagnosticStr(entry.package_name),
            .module = diagnosticStr(entry.module_name),
        };
        visit(ctx, &report);
    }
    return .ok;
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
