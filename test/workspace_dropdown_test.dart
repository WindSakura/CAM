import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:guizhen_cam/app_controller.dart';
import 'package:guizhen_cam/core/models.dart';
import 'package:guizhen_cam/ui/theme.dart';
import 'package:guizhen_cam/ui/workspace.dart';

void main() => registerDropdownTests();

void registerDropdownTests({bool capture = false}) {
  final boundary = GlobalKey();
  final selector = find.byType(DropdownMenu<String>);

  StorageDrive drive(String path, String label, {bool removable = false}) =>
      StorageDrive(
        path: path,
        label: label,
        serial: path,
        removable: removable,
        free: 1024,
        total: 2048,
      );

  Future<AppController> mount(WidgetTester tester, Size size) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final vm = AppController(dataDirectory: 'unused-dropdown-test');
    addTearDown(vm.dispose);
    vm.drives = [
      drive('C:\\', 'WindowsX'),
      drive('D:\\', 'WD_BLACK SN770'),
      drive('E:\\', 'CAMERA', removable: true),
    ];
    vm.sourcePath = 'C:\\';
    await tester.pumpWidget(
      MaterialApp(
        theme: camTheme(),
        home: Scaffold(
          body: RepaintBoundary(
            key: boundary,
            child: Padding(
              padding: const EdgeInsets.all(24),
              child: ListenableBuilder(
                listenable: vm,
                builder: (context, _) =>
                    Workspace(vm: vm, browse: (_) async {}, showPaths: () {}),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    return vm;
  }

  Future<void> snapshot(WidgetTester tester, String name) async {
    if (!capture) return;
    final render =
        boundary.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    // Capture the root overlay too, so the open menu appears in the image.
    final root = tester.binding.renderViews.first;
    final layer = root.debugLayer! as OffsetLayer;
    final image = await layer.toImage(Offset.zero & root.size);
    final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
    await tester.runAsync(() async {
      final directory = Directory('verification/screenshots/material-dropdown');
      await directory.create(recursive: true);
      await File('${directory.path}/$name.png')
          .writeAsBytes(bytes!.buffer.asUint8List());
    });
    image.dispose();
    expect(render.debugNeedsPaint, isFalse);
  }

  for (final size in [const Size(1280, 800), const Size(1920, 1080)]) {
    testWidgets('Network source entry and UNC paths fit at $size', (
      tester,
    ) async {
      final vm = await mount(tester, size);
      vm.drives.add(
        StorageDrive(
          path: '\\\\CAM-NAS\\Media\\',
          label: 'CAM NAS · 共享素材',
          serial: '',
          removable: false,
          network: true,
          free: 0,
          total: 0,
        ),
      );
      vm.notifyListeners();
      await tester.pumpAndSettle();
      await tester.tap(selector);
      await tester.pumpAndSettle();
      expect(find.widgetWithText(MenuItemButton, '网络共享文件夹…'), findsWidgets);
      final item = find
          .widgetWithText(
            MenuItemButton,
            '\\\\CAM-NAS\\Media\\ CAM NAS · 共享素材 · 网络',
          )
          .hitTestable();
      await tester.tap(item);
      await tester.pumpAndSettle();
      expect(vm.sourcePath, '\\\\CAM-NAS\\Media\\');
      expect(vm.sourceDrive?.network, isTrue);
      expect(tester.takeException(), isNull);
    });
  }

  for (final width in [1280.0, 1920.0, 1000.0]) {
    testWidgets('Material drive selector fits and selects at width $width', (
      tester,
    ) async {
      final vm = await mount(tester, Size(width, width == 1920 ? 1080 : 800));
      expect(tester.widget<DropdownMenu<String>>(selector).selectOnly, isTrue);
      await snapshot(tester, 'closed-${width.toInt()}');
      await tester.tap(selector);
      await tester.pumpAndSettle();
      expect(find.byIcon(Icons.check_rounded).hitTestable(), findsOneWidget);
      await snapshot(tester, 'open-${width.toInt()}');
      await tester.tap(
        find
            .widgetWithText(MenuItemButton, 'D:\\ WD_BLACK SN770')
            .hitTestable(),
      );
      await tester.pumpAndSettle();
      expect(vm.sourcePath, 'D:\\');
      expect(
        tester.widget<DropdownMenu<String>>(selector).initialSelection,
        'D:\\',
      );
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('Escape dismisses and keyboard opens the select-only menu', (
    tester,
  ) async {
    final vm = await mount(tester, const Size(1280, 800));
    await tester.tap(selector);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(MenuItemButton).hitTestable(), findsNothing);
    expect(vm.sourcePath, 'C:\\');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.byType(MenuItemButton).hitTestable(), findsWidgets);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(find.byType(MenuItemButton).hitTestable(), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Scanning and planning disable the device menu', (tester) async {
    final vm = await mount(tester, const Size(1280, 800));
    for (final planning in [false, true]) {
      vm.operation = planning ? '' : 'scan';
      vm.planning = planning;
      vm.notifyListeners();
      await tester.pumpAndSettle();
      expect(tester.widget<DropdownMenu<String>>(selector).enabled, isFalse);
      await tester.tap(selector, warnIfMissed: false);
      await tester.pumpAndSettle();
      expect(find.byType(MenuItemButton).hitTestable(), findsNothing);
      expect(vm.sourcePath, 'C:\\');
    }
  });

  testWidgets('Manual paths and refreshed drive labels stay in sync', (
    tester,
  ) async {
    final vm = await mount(tester, const Size(1280, 800));
    vm.setSource('E:\\DCIM');
    await tester.pumpAndSettle();
    expect(
      tester.widget<DropdownMenu<String>>(selector).initialSelection,
      'E:\\',
    );
    vm.drives[2] = drive('E:\\', 'RENAMED', removable: true);
    vm.notifyListeners();
    await tester.pumpAndSettle();
    final textField = find.descendant(
      of: selector,
      matching: find.byType(TextField),
    );
    expect(
      tester.widget<TextField>(textField).controller!.text,
      contains('RENAMED'),
    );
    vm.setSource('Z:\\manual');
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(textField).controller!.text, isEmpty);
    vm.drives.clear();
    vm.notifyListeners();
    await tester.pumpAndSettle();
    expect(selector, findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Long volume labels do not overflow the narrow workspace', (
    tester,
  ) async {
    final vm = await mount(tester, const Size(1000, 800));
    vm.drives[0] = drive(
      'C:\\',
      List.filled(16, 'Long camera archive').join(' '),
    );
    vm.notifyListeners();
    await tester.pumpAndSettle();
    await tester.tap(selector);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });
}
