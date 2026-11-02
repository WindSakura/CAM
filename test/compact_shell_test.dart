import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:guizhen_cam/app_controller.dart';
import 'package:guizhen_cam/core/models.dart';
import 'package:guizhen_cam/main.dart';
import 'package:guizhen_cam/ui/theme.dart';
import 'package:guizhen_cam/ui/workspace.dart';
import 'package:guizhen_cam/ui/shell.dart';
import 'package:window_manager/window_manager.dart';

// Fixtures never start the worker or persist preferences.
class PreviewController extends AppController {
  PreviewController() : super(dataDirectory: 'unused-compact-test');
  @override
  Future<void> flushSettings() async {}
  @override
  void invalidatePreview() {
    plan = null;
  }

  @override
  void updateSettings(void Function(AppSettings) update) {
    if (busy) return;
    update(settings);
    notifyListeners();
  }
}

void main() => registerCompactTests();

void registerCompactTests() {
  final calls = <MethodCall>[];
  final windowChannel = const MethodChannel('window_manager');
  setUp(() {
    calls.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(windowChannel, (call) async {
          calls.add(call);
          return null;
        });
  });
  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(windowChannel, null);
  });

  Future<PreviewController> mount(WidgetTester tester, Size size) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final vm = PreviewController();
    addTearDown(vm.dispose);
    vm.settings = AppSettings(
      destination: r'D:\Media',
      project: '秋日山野',
      device: 'Sony A7M4',
      sound: false,
    );
    vm.sourcePath = r'E:\DCIM';
    vm.drives = [
      StorageDrive(
        path: 'E:\\',
        label: 'SONY_A7M4',
        serial: 'test',
        removable: true,
        free: 100,
        total: 1000,
      ),
    ];
    final files = List.generate(
      6,
      (i) => MediaFile(
        id: '$i',
        source: 'E:\\DCIM\\CAM_$i.${i.isEven ? 'JPG' : 'MP4'}',
        relative: 'CAM_$i',
        size: 1024 * (i + 1),
        modifiedMs: 0,
        capturedMs: DateTime(
          2026,
          11,
          1,
          9 + (i ~/ 2) * 3,
        ).millisecondsSinceEpoch,
        dateSource: i == 5 ? 'modified' : 'exif',
        category: i.isEven ? 'photo' : 'video',
      ),
    );
    vm.scanResult = ScanResult(vm.sourcePath, files, []);
    vm.selectedIds.addAll(files.map((f) => f.id));
    vm.plan = ArchivePlan(
      id: 'fixture',
      source: vm.sourcePath,
      root: r'D:\Media\秋日山野',
      entries: files
          .map((f) => PlannedFile(f, 'D:\\Media\\秋日山野\\${f.name}'))
          .toList(),
      freeBytes: 1024 * 1024 * 1024,
      warnings: [],
    );
    await tester.pumpWidget(CamApp(controller: vm));
    await tester.pumpAndSettle();
    return vm;
  }

  for (final size in [
    const Size(1280, 800),
    const Size(1920, 1080),
    const Size(1000, 720),
  ]) {
    testWidgets('CAM shell and preview remain reachable at $size', (
      tester,
    ) async {
      final vm = await mount(tester, size);
      expect(
        find.text('CAM'),
        size.width < 1180 ? findsNothing : findsOneWidget,
      );
      expect(find.textContaining('归帧'), findsNothing);
      expect(
        find.byKey(const ValueKey('inline-preview')),
        size.width >= 1280 ? findsOneWidget : findsNothing,
      );
      expect(
        find.byKey(const ValueKey('scan-button')).hitTestable(),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('start-import')).hitTestable(),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const ValueKey('preview-paths')));
      await tester.pumpAndSettle();
      expect(find.text('完整目标路径'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(vm.selected.length, 6);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('All task states retain a usable workspace and dock', (
    tester,
  ) async {
    final vm = await mount(tester, const Size(1280, 800));
    for (final kind in ['scan', 'copy', 'verify', 'compare']) {
      vm.operation = kind == 'scan' ? 'scan' : 'import';
      vm.activity = TransferActivity(
        kind: kind,
        current: r'E:\DCIM\C0001.MP4',
        count: 6,
        index: 2,
        fileBytes: 30,
        fileTotal: 100,
        progress: .3,
      );
      vm.notifyListeners();
      await tester.pump();
      expect(
        find.byKey(const ValueKey('cancel-task')).hitTestable(),
        findsOneWidget,
      );
      expect(tester.getSize(find.byType(Workspace)).height, greaterThan(300));
      expect(tester.takeException(), isNull);
    }
    vm.operation = '';
    for (final status in ['partial', 'cancelled', 'completed']) {
      vm.report = ImportReport(
        id: status,
        started: '',
        root: r'D:\Media',
        status: status,
        entries: [
          FileRecord(
            source: 'source',
            destination: 'dest',
            size: 100,
            status: status == 'completed'
                ? 'success'
                : status == 'partial'
                ? 'failed'
                : 'cancelled',
          ),
        ],
      );
      vm.notifyListeners();
      await tester.pumpAndSettle();
      final primary = tester.widget<FilledButton>(
        find.byKey(const ValueKey('report-primary')),
      );
      expect(
        (primary.child! as Text).data,
        status == 'completed' ? '打开目标目录' : '重试未完成项',
      );
      expect(tester.getSize(find.byType(Workspace)).height, greaterThan(300));
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets('Date selection, category filters and batch interval are wired', (
    tester,
  ) async {
    final vm = await mount(tester, const Size(1920, 1080));
    final dateRow = find
        .ancestor(of: find.text('2026-11-01').first, matching: find.byType(Row))
        .first;
    await tester.tap(
      find.descendant(of: dateRow, matching: find.byType(Checkbox)).first,
    );
    await tester.pumpAndSettle();
    expect(vm.selected, isEmpty);
    await tester.tap(find.text('全选'));
    await tester.pumpAndSettle();
    expect(vm.selected.length, 6);
    await tester.tap(find.widgetWithText(FilterChip, '视频 3'));
    await tester.pumpAndSettle();
    expect(vm.selected.length, 3);
    await tester.tap(find.byTooltip('设置拍摄批次间隔'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.widgetWithText(CheckedPopupMenuItem<int>, '180 分钟').hitTestable(),
    );
    await tester.pumpAndSettle();
    expect(vm.settings.gapMinutes, 180);
    expect(vm.batches.length, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Notifications are above the dock, not on top of task controls', (
    tester,
  ) async {
    await mount(tester, const Size(1280, 800));
    final context = tester.element(find.byType(Workspace));
    ScaffoldMessenger.of(context)
        .showSnackBar(const SnackBar(content: Text('测试通知')));
    await tester.pumpAndSettle();
    final snack = tester.getRect(find.byType(SnackBar));
    final start = tester.getRect(find.byKey(const ValueKey('start-import')));
    expect(snack.bottom, lessThanOrEqualTo(start.top));
    expect(tester.takeException(), isNull);
  });

  testWidgets('Old notifications are cleared when a new task starts', (
    tester,
  ) async {
    final vm = await mount(tester, const Size(1280, 800));
    ScaffoldMessenger.of(tester.element(find.byType(Workspace)))
        .showSnackBar(const SnackBar(content: Text('旧任务提示')));
    await tester.pumpAndSettle();
    vm.operation = 'import';
    vm.activity = TransferActivity(kind: 'copy');
    vm.notifyListeners();
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('旧任务提示'), findsNothing);
    expect(
      find.byKey(const ValueKey('cancel-task')).hitTestable(),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('Idle close uses the normal native window close lifecycle', (
    tester,
  ) async {
    await mount(tester, const Size(1280, 800));
    calls.clear();
    (tester.state(find.byType(CamShell)) as WindowListener).onWindowClose();
    await tester.pumpAndSettle();
    expect(calls.map((call) => call.method), ['setPreventClose', 'close']);
    expect(calls.first.arguments, {'isPreventClose': false});
  });

  for (final size in [const Size(1280, 800), const Size(1920, 1080)]) {
    testWidgets(
      'Three copy engines are selectable and locked during a task at $size',
      (tester) async {
        final vm = await mount(tester, size);
        vm.changePage(3);
        await tester.pumpAndSettle();
        for (final mode in copyModeLabels.keys) {
          await tester.ensureVisible(find.byKey(ValueKey('copy-mode-$mode')));
          await tester.tap(find.byKey(ValueKey('copy-mode-$mode')));
          await tester.pumpAndSettle();
          expect(vm.settings.copyMode, mode);
          expect(tester.takeException(), isNull);
        }
        await tester.ensureVisible(
          find.byKey(const ValueKey('copy-mode-externalFastCopy')),
        );
        await tester.tap(
          find.byKey(const ValueKey('copy-mode-externalFastCopy')),
        );
        await tester.pumpAndSettle();
        expect(find.text('外部 FastCopy.exe 路径'), findsOneWidget);
        vm.operation = 'import';
        vm.notifyListeners();
        await tester.pump(const Duration(milliseconds: 200));
        expect(
          tester
              .widget<RadioListTile<String>>(
                find.byKey(const ValueKey('copy-mode-dart')),
              )
              .enabled,
          isFalse,
        );
      },
    );
  }

  testWidgets('Closing while copying keeps the task open', (tester) async {
    final vm = await mount(tester, const Size(1280, 800));
    vm.operation = 'import';
    calls.clear();
    (tester.state(find.byType(CamShell)) as WindowListener).onWindowClose();
    await tester.pumpAndSettle();
    expect(find.text('任务仍在进行'), findsOneWidget);
    expect(calls, isEmpty);
    await tester.tap(find.text('返回任务'));
    await tester.pumpAndSettle();
    expect(vm.busy, isTrue);
  });

  testWidgets('Cancelled manual folder selection restores the drive label', (
    tester,
  ) async {
    final vm = await mount(tester, const Size(1280, 800));
    var browsed = false;
    await tester.pumpWidget(
      MaterialApp(
        theme: camTheme(),
        home: Scaffold(
          body: Workspace(
            vm: vm,
            browse: (_) async {
              browsed = true;
            },
            showPaths: () {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final selector = find.byType(DropdownMenu<String>);
    await tester.tap(selector);
    await tester.pumpAndSettle();
    // Exercise the selector without opening a native file dialog.
    await tester.tap(
      find.widgetWithText(MenuItemButton, '选择本地文件夹…').hitTestable(),
    );
    await tester.pumpAndSettle();
    expect(browsed, isTrue);
    final field = find.descendant(
      of: selector,
      matching: find.byType(TextField),
    );
    expect(
      tester.widget<TextField>(field).controller!.text,
      contains('SONY_A7M4'),
    );
    expect(vm.sourcePath, r'E:\DCIM');
    expect(tester.takeException(), isNull);
  });
}
