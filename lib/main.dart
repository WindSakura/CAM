import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:window_manager/window_manager.dart';

import 'app_controller.dart';
import 'core/models.dart';
import 'ui/shell.dart';
import 'ui/theme.dart';

Future<void> main(List<String> arguments) async {
  WidgetsFlutterBinding.ensureInitialized();
  await windowManager.ensureInitialized();
  final controller = AppController();
  await controller.initialize();
  final brightness = switch (controller.settings.themeMode) {
    themeModeDark => Brightness.dark,
    themeModeLight => Brightness.light,
    _ => WidgetsBinding.instance.platformDispatcher.platformBrightness,
  };
  await windowManager.waitUntilReadyToShow(
    WindowOptions(
      size: const Size(1500, 960),
      minimumSize: const Size(1000, 720),
      center: true,
      backgroundColor: camTheme(brightness: brightness).colorScheme.surface,
      title: 'CAM',
    ),
    () async {
      await windowManager.setBrightness(brightness);
      await windowManager.show();
      await windowManager.focus();
    },
  );
  runApp(CamApp(controller: controller));
}

class CamApp extends StatefulWidget {
  final AppController controller;
  const CamApp({super.key, required this.controller});

  @override
  State<CamApp> createState() => _CamAppState();
}

class _CamAppState extends State<CamApp> {
  static final _lightTheme = camTheme();
  static final _darkTheme = camTheme(brightness: Brightness.dark);
  late String _mode;

  @override
  void initState() {
    super.initState();
    _mode = widget.controller.settings.themeMode;
    widget.controller.addListener(_appearanceChanged);
  }

  void _appearanceChanged() {
    final mode = widget.controller.settings.themeMode;
    if (mode != _mode) setState(() => _mode = mode);
  }

  @override
  void didUpdateWidget(covariant CamApp oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_appearanceChanged);
      widget.controller.addListener(_appearanceChanged);
      _mode = widget.controller.settings.themeMode;
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_appearanceChanged);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'CAM',
    debugShowCheckedModeBanner: false,
    theme: _lightTheme,
    darkTheme: _darkTheme,
    themeMode: switch (_mode) {
      themeModeDark => ThemeMode.dark,
      themeModeLight => ThemeMode.light,
      _ => ThemeMode.system,
    },
    themeAnimationDuration:
        (MediaQuery.maybeDisableAnimationsOf(context) ??
            WidgetsBinding
                .instance
                .platformDispatcher
                .accessibilityFeatures
                .disableAnimations)
        ? Duration.zero
        : const Duration(milliseconds: 180),
    locale: const Locale('zh', 'CN'),
    supportedLocales: const [Locale('zh', 'CN'), Locale('en')],
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    scrollBehavior: const MaterialScrollBehavior().copyWith(scrollbars: true),
    home: CamShell(controller: widget.controller),
  );
}
