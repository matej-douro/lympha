//! C ABI over Roc's in-process embedding API.

const std = @import("std");
const build_options = @import("build_options");
const compile = @import("compile");
const lir = @import("lir");
const eval = @import("eval");
const check = @import("check");
const base = @import("base");
const builtins = @import("builtins");
const backend = @import("backend");
const roc_target = @import("roc_target");
const CoreCtx = @import("ctx").CoreCtx;

const Coordinator = compile.coordinator.Coordinator;
const Allocator = std.mem.Allocator;
const gpa = std.heap.c_allocator;

const runtime_arena_size: usize = 128 * 1024 * 1024;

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
    prepared: bool,
    lowered: ?lir.CheckedPipeline.LoweredProgram,
    view: ?lir.LirImage.ProgramView,
    static_strings: ?backend.StaticStringData.Table,
    runtime_buffer: ?[]align(16) u8,
    entrypoint_names: []const []const u8,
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

export fn roc_lang_roc_ops_size() callconv(.c) usize {
    return @sizeOf(builtins.host_abi.RocOps);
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
    return if (session.coordinator.hasUserErrors()) .compile_errors else .ok;
}

fn createSession(app_path: []const u8) !*Session {
    const session = try gpa.create(Session);
    session.* = .{
        .arena = std.heap.ArenaAllocator.init(gpa),
        .io_threaded = .init_single_threaded,
        .builtin_modules = undefined,
        .coordinator = undefined,
        .prepared = false,
        .lowered = null,
        .view = null,
        .static_strings = null,
        .runtime_buffer = null,
        .entrypoint_names = &.{},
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
    if (s.view) |*view| view.deinit();
    if (s.static_strings) |*table| table.deinit();
    if (s.lowered) |*lowered| lowered.deinit();
    if (s.runtime_buffer) |buffer| gpa.free(buffer);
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

export fn roc_lang_session_prepare(session: ?*Session) callconv(.c) Status {
    const s = session orelse return .invalid_argument;
    if (s.prepared) return .ok;

    prepareSession(s) catch |err| return statusFromError(err);
    return .ok;
}

fn prepareSession(session: *Session) !void {
    try session.coordinator.finishCheckedProgram(.executable_artifacts);
    const arena = session.arena.allocator();
    const buffer = try gpa.alignedAlloc(u8, .@"16", runtime_arena_size);
    errdefer gpa.free(buffer);

    var fba = std.heap.FixedBufferAllocator.init(buffer);
    const runtime_alloc = fba.allocator();

    const root = session.coordinator.executableRootCheckedArtifact();
    const imports = try session.coordinator.collectImportedArtifactViews(arena, root);
    const relations = try session.coordinator.collectRelationArtifactViews(arena, root);
    const lir_roots = try lir.CheckedPipeline.selectPlatformEntrypointRoots(
        arena,
        root.root_requests.runtime_requests.items(),
    );

    var lowered = try lir.CheckedPipeline.lowerCheckedModulesToLir(
        runtime_alloc,
        .{
            .root = check.CheckedArtifact.loweringViewWithRelations(root, relations),
            .imports = imports,
        },
        .{ .requests = lir_roots },
        .{
            .target_usize = base.target.TargetUsize.native,
            .post_check_executor = session.coordinator.postCheckExecutor(),
        },
    );
    var lowered_owned = true;
    errdefer if (lowered_owned) lowered.deinit();

    const entrypoints = try lowered.platformEntrypoints(runtime_alloc);
    const names = try lowered.platformEntrypointNames(arena, root);

    const header = try runtime_alloc.create(lir.LirImage.Header);
    try lir.LirImage.fillHeaderInBuffer(
        header,
        buffer.ptr,
        fba.end_index,
        &lowered.lir_result,
        entrypoints,
    );

    var view = try lir.LirImage.viewMappedImageWithAllocator(
        header,
        buffer.ptr,
        fba.end_index,
        lowered.target_usize,
        gpa,
    );
    errdefer view.deinit();

    var static_strings = try eval.LirInterpreter.buildStaticStrings(gpa, &view.store);
    errdefer static_strings.deinit();

    session.lowered = lowered;
    lowered_owned = false;
    session.view = view;
    session.static_strings = static_strings;
    session.runtime_buffer = buffer;
    session.entrypoint_names = names;
    session.prepared = true;
}

export fn roc_lang_session_entrypoint_count(session: ?*const Session) callconv(.c) u32 {
    const s = session orelse return 0;
    if (!s.prepared) return 0;
    return @intCast(s.entrypoint_names.len);
}

export fn roc_lang_session_entrypoint_name(
    session: ?*const Session,
    ordinal: u32,
    out_ptr: ?*?[*]const u8,
    out_len: ?*usize,
) callconv(.c) Status {
    const s = session orelse return .invalid_argument;
    const ptr_out = out_ptr orelse return .invalid_argument;
    const len_out = out_len orelse return .invalid_argument;
    if (!s.prepared) return .not_prepared;
    if (ordinal >= s.entrypoint_names.len) return .entrypoint_not_found;
    const name = s.entrypoint_names[ordinal];
    ptr_out.* = name.ptr;
    len_out.* = name.len;
    return .ok;
}

export fn roc_lang_session_run(
    session: ?*Session,
    ordinal: u32,
    arg_ptr: ?*anyopaque,
    ret_ptr: ?*anyopaque,
    ops: ?*const builtins.host_abi.RocOps,
) callconv(.c) Status {
    const s = session orelse return .invalid_argument;
    if (!s.prepared) return .not_prepared;
    const roc_ops = ops orelse return .invalid_argument;
    const view = if (s.view) |*v| v else return .not_prepared;
    const table = if (s.static_strings) |*t| t else return .not_prepared;

    var interp = eval.LirInterpreter.init(
        gpa,
        &view.store,
        &view.layouts,
        table.view(),
        @constCast(roc_ops),
    ) catch |err| return statusFromError(err);
    defer interp.deinit();

    _ = interp.runEntrypoint(view, ordinal, arg_ptr, ret_ptr) catch |err| {
        return statusFromError(err);
    };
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
