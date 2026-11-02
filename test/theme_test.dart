import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:guizhen_cam/app_controller.dart';
import 'package:guizhen_cam/core/engine.dart';
import 'package:guizhen_cam/core/models.dart';
import 'package:guizhen_cam/main.dart';
import 'package:guizhen_cam/ui/paths_dialog.dart';
import 'package:guizhen_cam/ui/theme.dart';
import 'package:guizhen_cam/ui/widgets.dart';
import 'package:guizhen_cam/ui/workspace.dart';

class AppearanceController extends AppController {
  AppearanceController() : super(dataDirectory: 'unused-appearance-test');
  @override
  Future<void> persistSettings() async {}
}

double contrast(Color foreground, Color background) {
  final a = foreground.computeLuminance();
  final b = background.computeLuminance();
  return (math.max(a, b) + .05) / (math.min(a, b) + .05);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('window_manager');
  final nativeCalls = <MethodCall>[];
  setUp(() {
    nativeCalls.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          nativeCalls.add(call);
          return null;
        });
  });
  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
  });

  test('Existing and malformed preferences default to system appearance', () {
    for (final value in [null, 'unknown', 17, {}, true]) {
      expect(
        AppSettings.fromJson({'themeMode': value}).themeMode,
        themeModeSystem,
      );
    }
    final settings = AppSettings.fromJson({
      'destination': r'\\CAM-NAS\Archive',
      'copyMode': copyModeEmbedded,
      'rules': {'renameLrf': true},
    });
    expect(settings.themeMode, themeModeSystem);
    expect(settings.destination, r'\\CAM-NAS\Archive');
    expect(settings.copyMode, copyModeEmbedded);
    expect(settings.rules.renameLrf, isTrue);
    for (final mode in themeModeLabels.keys) {
      settings.themeMode = mode;
      expect(settings.copy().themeMode, mode);
    }
  });

  test(
    'Theme selection persists without invalidating a running task or result',
    () async {
      final temp = await Directory.systemTemp.createTemp('cam-theme-settings-');
      final vm = AppController(dataDirectory: temp.path);
      try {
        final plan = ArchivePlan(
          id: 'keep-plan',
          source: 'source',
          root: 'target',
          entries: [],
          freeBytes: 100,
          warnings: [],
        );
        final report = ImportReport(
          id: 'keep-result',
          started: '',
          root: 'target',
        );
        vm.plan = plan;
        vm.lastPlan = plan;
        vm.report = report;
        vm.selectedIds.add('selected-file');
        vm.operation = 'import';
        vm.activity = TransferActivity(kind: 'verify', progress: .6);
        vm.settings.copyMode = copyModeEmbedded;
        vm.setThemeMode(themeModeDark);
        expect(vm.plan, same(plan));
        expect(vm.lastPlan, same(plan));
        expect(vm.report, same(report));
        expect(vm.selectedIds, {'selected-file'});
        expect(vm.activity!.progress, .6);
        expect(vm.settings.copyMode, copyModeEmbedded);
        expect(vm.busy, isTrue);
        vm.setThemeMode('invalid');
        expect(vm.settings.themeMode, themeModeDark);
        await vm.flushSettings();
        expect((await loadSettings(temp.path)).themeMode, themeModeDark);
      } finally {
        vm.dispose();
        await temp.delete(recursive: true);
      }
    },
  );

  for (final brightness in Brightness.values) {
    test('$brightness text and status colors have readable contrast', () {
      final theme = camTheme(brightness: brightness);
      final colors = theme.colorScheme;
      final tones = theme.extension<CamColors>()!;
      final pairs = <String, (Color, Color)>{
        'body': (colors.onSurface, tones.panel),
        'secondary text': (colors.onSurfaceVariant, tones.panel),
        'navigation': (colors.onSurfaceVariant, colors.surfaceContainerLow),
        'dialog': (colors.onSurface, colors.surfaceContainerHigh),
        'input': (colors.onSurface, theme.inputDecorationTheme.fillColor!),
        'button': (colors.onPrimary, colors.primary),
        'navigation selected': (
          colors.onPrimaryContainer,
          colors.primaryContainer,
        ),
        'menu selected': (
          colors.onSecondaryContainer,
          colors.secondaryContainer,
        ),
        'batch': (colors.onSurface, tones.selectedSurface),
        'success': (tones.success, tones.successContainer),
        'success icon': (tones.success, tones.panel),
        'warning': (tones.warning, tones.warningContainer),
        'warning text': (tones.warning, tones.panel),
        'error': (colors.onErrorContainer, colors.errorContainer),
        'log error': (colors.error, colors.surfaceContainerLow),
      };
      for (final entry in pairs.entries) {
        expect(
          contrast(entry.value.$1, entry.value.$2),
          greaterThanOrEqualTo(4.5),
          reason: '${entry.key} at $brightness',
        );
      }
      expect(
        contrast(colors.primary, theme.inputDecorationTheme.fillColor!),
        greaterThanOrEqualTo(3),
      );
      expect(theme.brightness, brightness);
    });
  }

  Future<AppearanceController> mount(WidgetTester tester, Size size) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final vm = AppearanceController();
    addTearDown(vm.dispose);
    vm.settings.themeMode = themeModeDark;
    vm.settings.sound = false;
    vm.settings.destination = r'D:\CAM Archive';
    vm.settings.project = '秋日山野';
    vm.settings.device = 'Sony A7M4';
    vm.sourcePath = r'E:\DCIM';
    vm.drives = [
      StorageDrive(
        path: 'E:\\',
        label: 'CAM 测试卡',
        serial: 'test',
        removable: true,
        free: 100,
        total: 200,
      ),
    ];
    final files = List.generate(
      4,
      (i) => MediaFile(
        id: '$i',
        source: 'E:\\DCIM\\CAM_$i.MP4',
        relative: 'CAM_$i.MP4',
        size: 1024,
        modifiedMs: 0,
        capturedMs: DateTime(2026, 11, 2, 9 + i * 2).millisecondsSinceEpoch,
        dateSource: i == 0 ? 'modified' : 'quicktime',
        category: 'video',
      ),
    );
    vm.scanResult = ScanResult(vm.sourcePath, files, []);
    vm.selectedIds.addAll(files.map((f) => f.id));
    vm.plan = ArchivePlan(
      id: 'dark-preview',
      source: vm.sourcePath,
      root: r'D:\CAM Archive\秋日山野',
      entries: files
          .map((f) => PlannedFile(f, 'D:\\CAM Archive\\秋日山野\\${f.name}'))
          .toList(),
      freeBytes: 100000000,
      warnings: [],
    );
    await tester.pumpWidget(CamApp(controller: vm));
    await tester.pumpAndSettle();
    return vm;
  }

  Brightness currentBrightness(WidgetTester tester) =>
      Theme.of(tester.element(find.byType(Workspace))).brightness;

  testWidgets(
    'Log colors distinguish result prefixes from counts and file names',
    (tester) async {
      await mount(tester, const Size(1280, 800));
      final context = tester.element(find.byType(Workspace));
      expect(logForeground(context, '全部校验完成：成功 3，失败 0'), context.tones.success);
      expect(
        logForeground(context, '2026-11-02T17:43:00.123 校验成功 · 失败样片.MP4'),
        context.tones.success,
      );
      expect(
        logForeground(context, '2026-11-02T17:43:00.123 失败 · C0001.MP4 · 读取失败'),
        context.colors.error,
      );
      expect(logForeground(context, '部分文件失败：成功 2，失败 1'), context.colors.error);
      expect(
        logForeground(context, '任务已取消：成功 0，失败 0，取消 3'),
        context.tones.warning,
      );
      expect(
        logForeground(context, '扫描完成：失败样片.MP4'),
        context.colors.onSurfaceVariant,
      );
    },
  );

  for (final size in [
    const Size(1280, 800),
    const Size(1920, 1080),
    const Size(1000, 720),
  ]) {
    testWidgets('Dark pages, menus, dialogs and task states fit at $size', (
      tester,
    ) async {
      final vm = await mount(tester, size);
      expect(currentBrightness(tester), Brightness.dark);
      await tester.tap(find.byType(DropdownMenu<String>));
      await tester.pumpAndSettle();
      expect(find.text('网络共享文件夹…'), findsWidgets);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('preview-paths')));
      await tester.pumpAndSettle();
      expect(find.byType(PathsDialog), findsOneWidget);
      expect(
        Theme.of(tester.element(find.byType(PathsDialog))).brightness,
        Brightness.dark,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      for (final page in [1, 2, 3, 0]) {
        await tester.tap(find.byKey(ValueKey('nav-$page')));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull, reason: 'page $page at $size');
      }
      for (final kind in ['scan', 'copy', 'verify', 'compare']) {
        vm.operation = kind == 'scan' ? 'scan' : 'import';
        vm.activity = TransferActivity(
          kind: kind,
          current: r'E:\DCIM\CAM_0.MP4',
          index: 1,
          count: 4,
          fileBytes: 40,
          fileTotal: 100,
          progress: .4,
        );
        vm.notifyListeners();
        await tester.pump(const Duration(milliseconds: 250));
        expect(
          find.byKey(const ValueKey('cancel-task')).hitTestable(),
          findsOneWidget,
        );
        expect(tester.takeException(), isNull);
      }
      vm.operation = '';
      for (final status in ['partial', 'cancelled', 'completed']) {
        vm.report = ImportReport(
          id: status,
          started: '',
          root: 'target',
          status: status,
          entries: [
            FileRecord(
              source: 'source',
              destination: 'target',
              size: 1,
              status: status == 'completed' ? 'success' : 'failed',
            ),
          ],
        );
        vm.notifyListeners();
        await tester.pumpAndSettle();
        expect(
          find.byKey(const ValueKey('report-primary')).hitTestable(),
          findsOneWidget,
        );
        expect(tester.takeException(), isNull);
      }
      vm.report = null;
      vm.error = '网络连接已断开，请恢复连接后重试。Windows 53';
      vm.notifyListeners();
      await tester.pumpAndSettle();
      final banner = tester.widget<Material>(
        find.byKey(const ValueKey('error-banner')),
      );
      final theme = Theme.of(tester.element(find.byType(Workspace)));
      expect(banner.color, theme.colorScheme.errorContainer);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'Appearance controls work during transfer and follow live system changes',
    (tester) async {
      final vm = await mount(tester, const Size(1280, 800));
      final originalPlan = vm.plan;
      await tester.tap(find.byKey(const ValueKey('nav-3')));
      await tester.pumpAndSettle();
      vm.operation = 'import';
      vm.activity = TransferActivity(kind: 'verify', progress: .5);
      vm.notifyListeners();
      await tester.pump();
      await tester.tap(find.text('浅色').hitTestable());
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 250));
      expect(vm.settings.themeMode, themeModeLight);
      expect(vm.plan, same(originalPlan));
      expect(
        Theme.of(
          tester.element(find.byKey(const ValueKey('theme-mode-selector'))),
        ).brightness,
        Brightness.light,
      );
      expect(
        nativeCalls.any(
          (c) =>
              c.method == 'setBrightness' &&
              (c.arguments as Map)['brightness'] == 'light',
        ),
        isTrue,
      );
      tester.binding.platformDispatcher.platformBrightnessTestValue =
          Brightness.dark;
      addTearDown(
        tester.binding.platformDispatcher.clearPlatformBrightnessTestValue,
      );
      await tester.tap(find.text('跟随系统').hitTestable());
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 250));
      expect(
        Theme.of(
          tester.element(find.byKey(const ValueKey('theme-mode-selector'))),
        ).brightness,
        Brightness.dark,
      );
      tester.binding.platformDispatcher.platformBrightnessTestValue =
          Brightness.light;
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 250));
      expect(
        Theme.of(
          tester.element(find.byKey(const ValueKey('theme-mode-selector'))),
        ).brightness,
        Brightness.light,
      );
      vm.setThemeMode(themeModeDark);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 250));
      tester.binding.platformDispatcher.platformBrightnessTestValue =
          Brightness.dark;
      tester.binding.platformDispatcher.platformBrightnessTestValue =
          Brightness.light;
      await tester.pump();
      expect(
        Theme.of(
          tester.element(find.byKey(const ValueKey('theme-mode-selector'))),
        ).brightness,
        Brightness.dark,
      );
      expect(vm.busy, isTrue);
      expect(vm.selected.length, 4);
      expect(tester.takeException(), isNull);
      await vm.flushSettings();
    },
  );
}
