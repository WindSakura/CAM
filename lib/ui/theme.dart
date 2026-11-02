import 'package:flutter/material.dart';

@immutable
class CamColors extends ThemeExtension<CamColors> {
  final Color panel;
  final Color border;
  final Color selectedSurface;
  final Color selectedOutline;
  final Color success;
  final Color successContainer;
  final Color warning;
  final Color warningContainer;

  const CamColors({
    required this.panel,
    required this.border,
    required this.selectedSurface,
    required this.selectedOutline,
    required this.success,
    required this.successContainer,
    required this.warning,
    required this.warningContainer,
  });

  @override
  CamColors copyWith({
    Color? panel,
    Color? border,
    Color? selectedSurface,
    Color? selectedOutline,
    Color? success,
    Color? successContainer,
    Color? warning,
    Color? warningContainer,
  }) => CamColors(
    panel: panel ?? this.panel,
    border: border ?? this.border,
    selectedSurface: selectedSurface ?? this.selectedSurface,
    selectedOutline: selectedOutline ?? this.selectedOutline,
    success: success ?? this.success,
    successContainer: successContainer ?? this.successContainer,
    warning: warning ?? this.warning,
    warningContainer: warningContainer ?? this.warningContainer,
  );

  @override
  CamColors lerp(CamColors? other, double t) {
    if (other == null) return this;
    return CamColors(
      panel: Color.lerp(panel, other.panel, t)!,
      border: Color.lerp(border, other.border, t)!,
      selectedSurface: Color.lerp(selectedSurface, other.selectedSurface, t)!,
      selectedOutline: Color.lerp(selectedOutline, other.selectedOutline, t)!,
      success: Color.lerp(success, other.success, t)!,
      successContainer: Color.lerp(
        successContainer,
        other.successContainer,
        t,
      )!,
      warning: Color.lerp(warning, other.warning, t)!,
      warningContainer: Color.lerp(
        warningContainer,
        other.warningContainer,
        t,
      )!,
    );
  }
}

extension CamThemeContext on BuildContext {
  ColorScheme get colors => Theme.of(this).colorScheme;
  CamColors get tones => Theme.of(this).extension<CamColors>()!;
}

ThemeData camTheme({Brightness brightness = Brightness.light}) {
  final dark = brightness == Brightness.dark;
  final scheme =
      ColorScheme.fromSeed(
        seedColor: const Color(0xff647b8b),
        brightness: brightness,
      ).copyWith(
        primary: dark ? const Color(0xffadcde5) : const Color(0xff4b6171),
        onPrimary: dark ? const Color(0xff163447) : Colors.white,
        primaryContainer: dark
            ? const Color(0xff304a5d)
            : const Color(0xffcee6f8),
        onPrimaryContainer: dark
            ? const Color(0xffcee6f8)
            : const Color(0xff041e2b),
        secondary: dark ? const Color(0xffb5c9d8) : const Color(0xff4f616d),
        onSecondary: dark ? const Color(0xff20333f) : Colors.white,
        secondaryContainer: dark
            ? const Color(0xff354a56)
            : const Color(0xffd2e5f4),
        onSecondaryContainer: dark
            ? const Color(0xffd1e6f4)
            : const Color(0xff0d2532),
        surface: dark ? const Color(0xff11181e) : const Color(0xfff6fafe),
        onSurface: dark ? const Color(0xffe0e7ee) : const Color(0xff181c1f),
        onSurfaceVariant: dark
            ? const Color(0xffbec9d2)
            : const Color(0xff41484d),
        outline: dark ? const Color(0xff8b969f) : const Color(0xff71787e),
        outlineVariant: dark
            ? const Color(0xff414e58)
            : const Color(0xffc1c7ce),
        surfaceContainerLowest: dark ? const Color(0xff0c1217) : Colors.white,
        surfaceContainerLow: dark
            ? const Color(0xff182128)
            : const Color(0xfff0f4f8),
        surfaceContainer: dark
            ? const Color(0xff1c262e)
            : const Color(0xffebeef3),
        surfaceContainerHigh: dark
            ? const Color(0xff27333d)
            : const Color(0xffe5e8ed),
        surfaceContainerHighest: dark
            ? const Color(0xff323f49)
            : const Color(0xffdfe3e7),
        error: dark ? const Color(0xffffb4ab) : const Color(0xffba1a1a),
        onError: dark ? const Color(0xff690005) : Colors.white,
        errorContainer: dark
            ? const Color(0xff59302f)
            : const Color(0xffffdad6),
        onErrorContainer: dark
            ? const Color(0xffffdad6)
            : const Color(0xff410002),
      );
  final tones = CamColors(
    panel: dark ? scheme.surfaceContainer : scheme.surfaceContainerLowest,
    border: dark ? const Color(0xff394650) : const Color(0xffe2e7ed),
    selectedSurface: dark ? const Color(0xff263c4c) : const Color(0xfff0f6fb),
    selectedOutline: dark ? const Color(0xff66859d) : const Color(0xffbfd6e8),
    success: dark ? const Color(0xff9ad7b8) : const Color(0xff25634d),
    successContainer: dark ? const Color(0xff173b2b) : const Color(0xffd8f0e3),
    warning: dark ? const Color(0xfff1c76f) : const Color(0xff735100),
    warningContainer: dark ? const Color(0xff3e3014) : const Color(0xfffff3d6),
  );
  final base = ThemeData(
    useMaterial3: true,
    colorScheme: scheme,
    extensions: [tones],
    fontFamily: 'Microsoft YaHei UI',
    fontFamilyFallback: const ['Microsoft YaHei', 'Segoe UI'],
    scaffoldBackgroundColor: scheme.surface,
    visualDensity: VisualDensity.compact,
  );
  return base.copyWith(
    textTheme: base.textTheme
        .copyWith(
          headlineLarge: const TextStyle(
            fontSize: 24,
            height: 1.35,
            fontWeight: FontWeight.w700,
          ),
          titleLarge: const TextStyle(
            fontSize: 20,
            height: 1.4,
            fontWeight: FontWeight.w600,
          ),
          titleMedium: const TextStyle(
            fontSize: 16,
            height: 1.4,
            fontWeight: FontWeight.w600,
          ),
          bodyMedium: const TextStyle(fontSize: 14, height: 1.5),
          bodySmall: TextStyle(
            fontSize: 12,
            height: 1.5,
            color: scheme.onSurfaceVariant,
          ),
          labelLarge: const TextStyle(
            fontSize: 13,
            fontWeight: FontWeight.w600,
          ),
        )
        .apply(bodyColor: scheme.onSurface, displayColor: scheme.onSurface),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: dark ? scheme.surfaceContainerLow : tones.panel,
      hintStyle: TextStyle(color: scheme.onSurfaceVariant),
      isDense: true,
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
      border: OutlineInputBorder(
        borderRadius: BorderRadius.circular(12),
        borderSide: BorderSide(color: scheme.outlineVariant),
      ),
      enabledBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(12),
        borderSide: BorderSide(color: scheme.outlineVariant),
      ),
      disabledBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(12),
        borderSide: BorderSide(color: tones.border),
      ),
      focusedBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(12),
        borderSide: BorderSide(color: scheme.primary, width: 2),
      ),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        minimumSize: const Size(100, 42),
        padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 12),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      ),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        minimumSize: const Size(44, 44),
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      ),
    ),
    checkboxTheme: CheckboxThemeData(
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(4)),
    ),
    dividerTheme: DividerThemeData(
      color: dark ? tones.border : scheme.surfaceContainerHigh,
      thickness: 1,
      space: 24,
    ),
    dialogTheme: DialogThemeData(
      backgroundColor: dark ? scheme.surfaceContainerHigh : tones.panel,
      surfaceTintColor: Colors.transparent,
    ),
    popupMenuTheme: PopupMenuThemeData(
      color: dark ? scheme.surfaceContainerHigh : tones.panel,
      surfaceTintColor: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
    ),
    tooltipTheme: const TooltipThemeData(
      waitDuration: Duration(milliseconds: 450),
    ),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      insetPadding: const EdgeInsets.fromLTRB(20, 8, 20, 12),
      backgroundColor: dark ? scheme.surfaceContainerHighest : null,
      contentTextStyle: dark ? TextStyle(color: scheme.onSurface) : null,
      actionTextColor: dark ? scheme.primary : null,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
    ),
    progressIndicatorTheme: ProgressIndicatorThemeData(
      color: scheme.primary,
      linearTrackColor: scheme.surfaceContainerHighest,
    ),
  );
}
