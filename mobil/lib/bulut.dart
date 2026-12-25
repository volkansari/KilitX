// Mobil bulut: Firebase Realtime Database (REST) üzerinden öğrenci bilgisayarlarına komut ve
// değişiklik gönderme. Yönetim panelinin açık olması gerekmez; bilgisayarlar kayıtları kendileri
// dinler ve KilitX servisi telefonun anahtarıyla doğrular. Ayrıntılar: `common/src/bulut.rs`.

import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:shared_preferences/shared_preferences.dart';

import 'bulut_sifre.dart';
import 'i18n.dart';
import 'totp.dart';

const onlineSecs = 7 * 60;
const partSize = 512 * 1024;
const maxUpload = 25 * 1024 * 1024;

class BulutHatasi implements Exception {
  BulutHatasi(this.message);
  final String message;
  @override
  String toString() => message;
}

/// Anahtar yönetim panelinde silinmiş (ya da telefondan eklenip henüz etkinleşmemiş).
class AnahtarGecersiz extends BulutHatasi {
  AnahtarGecersiz()
      : super(tr('Bu anahtar yönetim panelinde silinmiş ya da henüz etkinleşmemiş. Sınıflara erişemez ve komut '
            'gönderemezsiniz. (Telefondan yeni eklenen anahtarlar yönetim paneli bir kez açılınca etkinleşir.) '
            'Okulun bulut veritabanı değiştiyse Ayarlar\'dan paneldeki bağlantı QR kodunu okutun.'));
}

/// Bir okulun düğümüne REST erişimi (`okullar/{sid}`).
class Rtdb {
  /// `vt`: okulun kendi veritabanı (sunucu adı, QR koddaki `d`). Ortak bir veritabanı yoktur.
  Rtdb(this.sid, {required this.vt});
  final String sid;
  final String vt;
  final _client = http.Client();

  Uri _uri(String path, [Map<String, String>? q]) => Uri.parse('https://$vt/okullar/$sid/$path.json').replace(queryParameters: q);

  Never _fail(http.Response r) {
    String msg = r.body;
    try {
      msg = (jsonDecode(r.body) as Map)['error']?.toString() ?? msg;
    } catch (_) {}
    throw BulutHatasi('Firebase ${r.statusCode}: $msg');
  }

  Future<http.Response> _run(Future<http.Response> f) async {
    try {
      return await f.timeout(const Duration(seconds: 60));
    } catch (e) {
      throw BulutHatasi(tr('İnternet bağlantısı kurulamadı ({hata})', {'hata': e}));
    }
  }

  Future<dynamic> get(String path, {bool shallow = false}) async {
    final r = await _run(_client.get(_uri(path, shallow ? {'shallow': 'true'} : null)));
    if (r.statusCode != 200) _fail(r);
    return jsonDecode(r.body);
  }

  Future<void> put(String path, Object? value) async {
    final r = await _run(_client.put(_uri(path, {'print': 'silent'}), body: jsonEncode(value)));
    if (r.statusCode != 200 && r.statusCode != 204) _fail(r);
  }

  Future<void> delete(String path) async {
    final r = await _run(_client.delete(_uri(path, {'print': 'silent'})));
    if (r.statusCode != 200 && r.statusCode != 204) _fail(r);
  }
}

/// Anahtarın okuldaki numarası ve yetkisi.
typedef AnahtarKimligi = ({int no, bool yonetici});

/// Telefondaki anahtarları okulun kayıtlarında (`anahtarlar`) arar: her kayıt yalnızca kendi anahtarıyla açılır.
/// Bulunanlar gizli anahtarla eşlenmiş olarak döner.
Future<Map<String, AnahtarKimligi>> findKeys(Baglanti b, Iterable<String> secrets) async =>
    matchKeys(await Rtdb(b.okul, vt: b.vt).get('anahtarlar'), b.okul, secrets);

Future<Map<String, AnahtarKimligi>> matchKeys(dynamic raw, String sid, Iterable<String> secrets) async {
  // Firebase ardışık küçük numaraları dizi olarak döndürür.
  final Map<dynamic, dynamic> records = raw is List ? raw.asMap() : (raw is Map ? raw : const {});
  final out = <String, AnahtarKimligi>{};
  for (final secret in secrets) {
    final own = keyFromSecret(secret);
    for (final e in records.entries) {
      final no = int.tryParse('${e.key}');
      final rec = Kayit.fromJson(e.value);
      if (no == null || rec == null) continue;
      try {
        final j = await rec.open(own, aad('anahtar', sid, '$no')) as Map;
        out[secret] = (no: no, yonetici: j['y'] == true);
        break;
      } catch (_) {}
    }
  }
  return out;
}

/// Bir öğrenci bilgisayarının son bildirdiği durum.
class Bilgisayar {
  Bilgisayar(this.id, Map j)
      : ad = j['ad']?.toString() ?? '',
        grup = j['grup']?.toString() ?? '',
        kilitli = j['kilitli'] == true,
        acan = j['acan']?.toString(),
        surum = j['surum']?.toString() ?? '',
        nics = (j['nics'] as List? ?? []).whereType<Map>().toList(),
        otomatikGiris = OtomatikDurum.fromJson(j['otomatik_giris']),
        uygulamalar = j['uygulamalar'] is List ? (j['uygulamalar'] as List).whereType<Map>().map(Uygulama.fromJson).toList() : null,
        t = (j['t'] as num?)?.toInt() ?? 0;
  final String id;
  final String ad;
  final String grup;
  final bool kilitli;
  final String? acan;
  final String surum;
  final List<Map> nics;

  /// Oturum açabilen hesaplar ve otomatik giriş ayarı (null: KilitX servisi yok ya da eski sürüm)
  final OtomatikDurum? otomatikGiris;

  /// Kurulu uygulamalar (null: KilitX servisi yok ya da eski sürüm)
  final List<Uygulama>? uygulamalar;
  final int t;

  bool get online => (unixNow() - t).abs() <= onlineSecs;
  List<String> get macs => nics.map((n) => n['mac']?.toString() ?? '').where((m) => m.isNotEmpty).toList();
}

/// Kurulu bir uygulama (common/src/uygulama.rs: Uygulama).
class Uygulama {
  const Uygulama(this.ad, this.surum, this.sessiz);
  final String ad;
  final String surum;

  /// Soru sormadan kaldırılabilir mi
  final bool sessiz;

  static Uygulama fromJson(Map j) => Uygulama(j['ad']?.toString() ?? '', j['surum']?.toString() ?? '', j['sessiz'] == true);
}

/// Bir bilgisayarın otomatik giriş durumu (common/src/otomatik_giris.rs: Durum).
class OtomatikDurum {
  const OtomatikDurum({required this.hesaplar, required this.hesap, required this.sifreGerekir, required this.hata});
  final List<String> hesaplar;

  /// Otomatik açılan hesap (boş: kapalı)
  final String hesap;

  /// Windows: hesabın şifresi gerekir
  final bool sifreGerekir;

  /// Ayarlanamıyorsa nedeni (boş: ayarlanabilir)
  final String hata;

  static OtomatikDurum? fromJson(Object? j) {
    if (j is! Map) return null;
    return OtomatikDurum(
      hesaplar: (j['hesaplar'] as List? ?? []).map((e) => '$e').toList(),
      hesap: j['hesap']?.toString() ?? '',
      sifreGerekir: j['sifre_gerekir'] == true,
      hata: j['hata']?.toString() ?? '',
    );
  }

  bool iceriyor(String h) => hesaplar.any((x) => x.toLowerCase() == h.toLowerCase());
}

/// Üreticinin karta verdiği kalıcı MAC adresi (büyük harf, ":" ile); boş, çok noktaya yayın ya da yerel
/// atanmış (rastgele Wi-Fi) adreste null. Rust tarafında `wol::burned_in`.
String? kaliciMac(String s) {
  final hex = s.replaceAll(RegExp(r'[:\-. ]'), '').toUpperCase();
  if (!RegExp(r'^[0-9A-F]{12}$').hasMatch(hex) || hex == '000000000000') return null;
  final ilk = int.parse(hex.substring(0, 2), radix: 16);
  if (ilk & 3 != 0) return null;
  return hex;
}

/// Aynı fiziksel MAC adresi ağda aynı anda iki bilgisayarda olamaz: ortak kalıcı MAC taşıyan kayıtlardan
/// yalnızca en yeni yazılan kalır (eski kimliklerle kalmış kayıtlar gösterilmez). Rust tarafında `eski_kopyalar`.
List<Bilgisayar> tekKayit(List<Bilgisayar> pcs) {
  final sirali = [...pcs]..sort((a, b) {
      final t = b.t.compareTo(a.t);
      return t != 0 ? t : a.id.compareTo(b.id);
    });
  final gorulen = <String>{};
  final out = <Bilgisayar>[];
  for (final p in sirali) {
    final macs = p.macs.map(kaliciMac).whereType<String>().toList();
    if (macs.any(gorulen.contains)) continue;
    gorulen.addAll(macs);
    out.add(p);
  }
  return out;
}

/// Telefondaki bir anahtarın okul bağlantısı.
class Okul {
  Okul._(this.db, this.no, this.own, this.kt, this.ka, this.admin, this.teacher);
  final Rtdb db;
  final String no;
  final List<int> own;
  final List<int> kt;
  final List<int>? ka;
  final bool admin;
  final String teacher;

  String get sid => db.sid;

  /// Anahtarın ortak anahtar kaydını okur (`anahtarlar/{no}`).
  static Future<Okul> connect({required String sid, required int no, required String secret, required String vt}) async {
    final db = Rtdb(sid, vt: vt);
    final own = keyFromSecret(secret);
    final j = await _keyRecord(db, '$no', own);
    final a = j['a'] as String?;
    return Okul._(db, '$no', own, decodeKey(j['t'] as String), a == null ? null : decodeKey(a), j['y'] == true, j['ad']?.toString() ?? '');
  }

  /// Anahtarın kaydı (`anahtarlar/{no}`). Panel anahtarı silince kayıt da silinir: `AnahtarGecersiz`.
  static Future<Map> _keyRecord(Rtdb db, String no, List<int> own) async {
    final rec = Kayit.fromJson(await db.get('anahtarlar/$no'));
    if (rec == null) throw AnahtarGecersiz();
    try {
      return await rec.open(own, aad('anahtar', db.sid, no)) as Map;
    } catch (_) {
      throw AnahtarGecersiz();
    }
  }

  /// Anahtar hâlâ geçerli mi (her komut ve değişiklikten önce)? Değilse `AnahtarGecersiz`.
  Future<void> ensureValid() => _keyRecord(db, no, own);

  /// Bilgisayarların durumları (okunamayan kayıtlar atlanır).
  Future<List<Bilgisayar>> computers() async {
    final raw = await db.get('bilgisayarlar');
    if (raw is! Map) return [];
    final out = <Bilgisayar>[];
    for (final e in raw.entries) {
      final rec = Kayit.fromJson(e.value);
      if (rec == null) continue;
      try {
        out.add(Bilgisayar(e.key as String, await rec.open(kt, aad('bilgisayar', sid, e.key as String)) as Map));
      } catch (_) {}
    }
    final tek = tekKayit(out);
    tek.sort((a, b) => a.ad.toLowerCase().compareTo(b.ad.toLowerCase()));
    return tek;
  }

  /// Yönetim panelinin son yazdığı durum (ayarlar, listeler); panel hiç açılmadıysa null.
  Future<Map<String, dynamic>?> adminState() async {
    if (ka == null) return null;
    final rec = Kayit.fromJson(await db.get('durum/yonetici'));
    if (rec == null) return null;
    return (await rec.open(ka!, aad('durum', sid, 'yonetici'))) as Map<String, dynamic>;
  }

  /// Anlık komut (kilitle, kilidi aç, mesaj, zil, güç, uyandır). Açık bilgisayarlar birkaç saniyede uygular.
  Future<void> command(Map<String, dynamic> komut) async {
    await ensureValid();
    final id = newRecordId();
    final rec = await Kayit.seal(no, own, aad('komut', sid, id), {'t': unixNow(), 'komut': komut});
    await db.put('olay/komutlar/$id', rec.toJson());
    _cleanCommands();
  }

  /// Eski komutları siler (yalnızca birkaç dakika geçerlidirler).
  Future<void> _cleanCommands() async {
    try {
      final keys = await db.get('olay/komutlar', shallow: true);
      if (keys is! Map) return;
      final limit = DateTime.now().millisecondsSinceEpoch - 10 * 60 * 1000;
      for (final id in keys.keys.cast<String>()) {
        final t = id.length >= 13 ? int.tryParse(id.substring(0, 13)) : null;
        if (t != null && t < limit) await db.delete('olay/komutlar/$id');
      }
    } catch (_) {}
  }

  /// Kalıcı değişiklik (yalnızca yönetici). Kimliği döner.
  Future<String> change(Map<String, dynamic> islem) async {
    await ensureValid();
    final id = newRecordId();
    final rec = await Kayit.seal(no, own, aad('islem', sid, id), {'t': unixNow(), 'islem': islem});
    await db.put('olay/islemler/$id', rec.toJson());
    await Bekleyen.add(sid, id, islem);
    return id;
  }

  /// Dosyayı ortak anahtarla şifreli parçalar hâlinde yükler; yükleme kimliğini döner.
  Future<String> upload(List<int> data, void Function(double) progress) async {
    await ensureValid();
    final upload = newRecordId();
    final parts = (data.length + partSize - 1) ~/ partSize;
    for (var i = 0; i < parts; i++) {
      final end = (i + 1) * partSize > data.length ? data.length : (i + 1) * partSize;
      final rec = await Kayit.sealBytes('', kt, aad('parca', sid, '$upload-$i'), data.sublist(i * partSize, end));
      await db.put('parcalar/$upload/$i', rec.toJson());
      progress((i + 1) / parts);
    }
    return upload;
  }
}

/// Telefonun gönderdiği, panelin henüz uygulamadığı değişiklikler (görünümde panelin durumuna eklenir).
class Bekleyen {
  static String _key(String sid) => 'bekleyen_$sid';

  static Future<List<Map<String, dynamic>>> load(String sid) async {
    final p = await SharedPreferences.getInstance();
    try {
      return (jsonDecode(p.getString(_key(sid)) ?? '[]') as List).cast<Map<String, dynamic>>();
    } catch (_) {
      return [];
    }
  }

  static Future<void> add(String sid, String id, Map<String, dynamic> islem) async {
    final v = await load(sid);
    v.add({'id': id, 'islem': islem});
    final p = await SharedPreferences.getInstance();
    await p.setString(_key(sid), jsonEncode(v));
  }

  /// Panelin uyguladıkları (`son` ve öncesi) ve 30 günden eskiler atılır.
  static Future<List<Map<String, dynamic>>> prune(String sid, String son) async {
    final limit = DateTime.now().millisecondsSinceEpoch - 30 * 24 * 3600 * 1000;
    final v = (await load(sid)).where((e) {
      final id = e['id'] as String;
      final t = int.tryParse(id.length >= 13 ? id.substring(0, 13) : '') ?? 0;
      return id.compareTo(son) > 0 && t > limit;
    }).toList();
    final p = await SharedPreferences.getInstance();
    await p.setString(_key(sid), jsonEncode(v));
    return v;
  }
}

/// Bekleyen değişiklikleri panelin durumuna uygular (panel kodundaki `apply_islem` ile aynı mantık).
Map<String, dynamic> applyPending(Map<String, dynamic> state, List<Map<String, dynamic>> pending) {
  final s = jsonDecode(jsonEncode(state)) as Map<String, dynamic>;
  List<dynamic> list(String k) => (s[k] ??= <dynamic>[]) as List<dynamic>;
  for (final p in pending) {
    final i = p['islem'] as Map<String, dynamic>;
    switch (i['tur']) {
      case 'okul':
        s['okul_bilgi'] = i['okul'];
      case 'ders_saatleri':
        s['dersler'] = i['dersler'];
        if (i['gunler'] != null) s['gun_dersleri'] = i['gunler'];
      case 'ayarlar':
        s['ayarlar'] = i['ayarlar'];
      case 'gruplar':
        s['gruplar'] = i['gruplar'];
      case 'duyuru_ekle':
        list('duyurular')
          ..removeWhere((a) => a['id'] == i['duyuru']['id'])
          ..add(i['duyuru']);
      case 'duyuru_sil':
        list('duyurular').removeWhere((a) => a['id'] == i['no']);
      case 'bildirim_ekle':
        list('bildirimler')
          ..removeWhere((a) => a['id'] == i['bildirim']['id'])
          ..add(i['bildirim']);
      case 'bildirim_sil':
        list('bildirimler').removeWhere((a) => a['id'] == i['no']);
      case 'medya_ekle':
        list('medya')
          ..removeWhere((a) => a['id'] == i['medya']['id'])
          ..add({...i['medya'] as Map, 'bekliyor': true});
      case 'medya_duzenle':
        for (final m in list('medya')) {
          if (m['id'] != i['no']) continue;
          if (i['etkin'] != null) m['enabled'] = i['etkin'];
          if (i['sure'] != null) m['seconds'] = i['sure'];
          if (i['gruplar'] != null) m['groups'] = i['gruplar'];
        }
      case 'medya_sil':
        list('medya').removeWhere((a) => a['id'] == i['no']);
      case 'sinav_ekle':
        list('sinavlar')
          ..removeWhere((a) => a['id'] == i['sinav']['id'])
          ..add(i['sinav']);
      case 'sinav_sil':
        list('sinavlar').removeWhere((a) => a['id'] == i['no']);
      case 'anahtar_ekle':
        list('anahtarlar').add({
          'no': i['no'],
          'ad': i['ogretmen'],
          'tur': i['yonetici'] == true ? 'Mobil kod (yönetici)' : 'Mobil kod (öğretmen)',
          'mobil': true,
          'yonetici': i['yonetici'],
          'olusturma': '',
          'bekliyor': true,
        });
      case 'anahtar_sil':
        list('anahtarlar').removeWhere((a) => a['no'] == i['no']);
    }
  }
  return s;
}
