// Çok dilli arayüz altyapısı (gettext tarzı), masaüstündeki `common/src/i18n.rs` ile aynı kurallar:
//
// - Kaynak dil Türkçedir; koddaki Türkçe metin aynı zamanda çeviri anahtarıdır:
//   `tr('Anahtar ekle')`. Çeviri yoksa metin olduğu gibi döner.
// - Değişkenler adlandırılmış yer tutucularla yazılır:
//   `tr('{n} bilgisayar kilitlendi', {'n': sayi})`.
// - Çeviriler `assets/locales/<dil>.json` dosyalarındadır. Yeni dil = yeni JSON dosyası.
//   Kaynak katalog ve yapay zekâ çeviri aracı: depo kökünde `araclar/ceviri.py`.

import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// Kaynak metnin etkin dildeki karşılığı; `{ad}` yer tutucuları [args] ile doldurulur.
String tr(String source, [Map<String, Object?> args = const {}]) {
  final text = I18n._map[source] ?? source;
  if (args.isEmpty) return text;
  return text.replaceAllMapped(RegExp(r'\{(\w+)\}'), (m) {
    final key = m.group(1)!;
    return args.containsKey(key) ? '${args[key]}' : m.group(0)!;
  });
}

class I18n {
  static const sourceLanguage = 'tr';
  static const _prefsKey = 'dil';
  static const _dir = 'assets/locales/';

  static Map<String, String> _map = const {};

  /// Etkin dil kodu; dil değişince arayüz yeniden çizilir.
  static final ValueNotifier<String> language = ValueNotifier(sourceLanguage);

  /// Kullanıcının seçimi ('' = cihazın dili).
  static String choice = '';

  /// Kullanılabilir diller: kod -> ad. İlki her zaman Türkçe.
  static final Map<String, String> languages = {sourceLanguage: 'Türkçe'};

  static Future<void> init() async {
    try {
      final manifest = await AssetManifest.loadFromAssetBundle(rootBundle);
      for (final path in manifest.listAssets()) {
        if (!path.startsWith(_dir) || !path.endsWith('.json')) continue;
        final code = path.substring(_dir.length, path.length - 5);
        if (code.startsWith('_') || code == sourceLanguage) continue;
        languages[code] = code;
      }
      final p = await SharedPreferences.getInstance();
      choice = p.getString(_prefsKey) ?? '';
    } catch (_) {}
    for (final code in languages.keys.toList()) {
      if (code == sourceLanguage) continue;
      final cat = await _load(code);
      final name = (cat?['_meta'] as Map?)?['name'];
      if (name is String && name.isNotEmpty) languages[code] = name;
    }
    await _apply();
  }

  /// Dili değiştirir ('' = cihazın dili) ve seçimi saklar.
  static Future<void> setChoice(String code) async {
    choice = code;
    try {
      final p = await SharedPreferences.getInstance();
      await p.setString(_prefsKey, code);
    } catch (_) {}
    await _apply();
  }

  static Future<void> _apply() async {
    final code = _resolve(choice.isNotEmpty ? choice : _deviceLanguage());
    Map<String, String> map = const {};
    if (code != sourceLanguage) {
      final cat = await _load(code);
      if (cat != null) {
        map = {
          for (final e in cat.entries)
            if (!e.key.startsWith('_') && e.value is String && (e.value as String).isNotEmpty) e.key: e.value as String,
        };
      }
    }
    _map = map;
    language.value = code;
  }

  static String _deviceLanguage() {
    final l = PlatformDispatcher.instance.locale;
    final region = l.countryCode;
    return region == null || region.isEmpty ? l.languageCode : '${l.languageCode}-$region';
  }

  /// "pt-BR" yoksa "pt"; o da yoksa kaynak dil.
  static String _resolve(String code) {
    if (languages.containsKey(code)) return code;
    final base = code.split(RegExp('[-_]')).first.toLowerCase();
    return languages.containsKey(base) ? base : sourceLanguage;
  }

  static Future<Map<String, dynamic>?> _load(String code) async {
    try {
      return jsonDecode(await rootBundle.loadString('$_dir$code.json')) as Map<String, dynamic>;
    } catch (e) {
      debugPrint('[i18n] $_dir$code.json okunamadı: $e');
      return null;
    }
  }
}
