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
    diagnostics: []u8,
    errors: u32,
    warnings: u32,
    prepared: bool,
    lowered: ?lir.CheckedPipeline.LoweredProgram,
    view: ?lir.LirImage.ProgramView,
    static_strings: ?backend.StaticStringData.Table,
    runtime_buffer: ?[]align(16) u8,
    entrypoint_names: []const []const u8,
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
        .prepared = false,
        .lowered = null,
        .view = null,
        .static_strings = null,
        .runtime_buffer = null,
        .entrypoint_names = &.{},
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
    if (session.view) |*view| view.deinit();
    if (session.static_strings) |*table| table.deinit();
    if (session.lowered) |*lowered| lowered.deinit();
    if (session.runtime_buffer) |buffer| gpa.free(buffer);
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

export fn roc_lang_session_prepare(session: ?*Session) callconv(.c) Status {
    const s = session orelse return .invalid_argument;
    if (s.prepared) return .ok;

    prepareSession(s) catch |err| return statusFromError(err);
    return .ok;
}

fn prepareSession(session: *Session) !void {
    try session.coordinator.finishCheckedProgram(.executable_artifacts);
    try refreshDiagnostics(session);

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
