import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:lab_kilit_mobil/bulut.dart';
import 'package:lab_kilit_mobil/bulut_sifre.dart';
import 'package:lab_kilit_mobil/totp.dart';

String hexOf(List<int> b) => b.map((e) => e.toRadixString(16).padLeft(2, '0')).join();

void main() {
  // Rust tarafındaki testle aynı vektör (common/src/bulut.rs: vector_matches_mobile).
  // Farklılaşırsa telefonun komutlarını bilgisayarlar doğrulayamaz.
  test('ortak şifreleme vektörü', () async {
    final key = keyFromSecret('abcd-efgh-jklm-npqr');
    expect(hexOf(key), '4b4eed38df2864546d3025fdf32efbf560cfa220b724317b73c377ede271f9c3');
    final nonce = List<int>.generate(12, (i) => i);
    final a = aad('komut', 'OKUL1234567890abcdefgh', '7');
    final c = await sealWithNonce(key, nonce, a, utf8.encode('{"t":1}'));
    expect(hexOf(c), '9eeee041aa0d68d35d850659f86238ff9241e765f1eb9b');
    expect(utf8.decode(await openBytes(key, nonce, a, c)), '{"t":1}');
    expect(() => openBytes(key, nonce, aad('komut', 'OKUL1234567890abcdefgh', '8'), c), throwsFormatException);
  });

  test('kayıt gidiş-dönüş', () async {
    final key = randomBytes(32);
    final r = await Kayit.seal('3', key, 'lk1|islem|s|i', {'t': 5});
    expect(base64.decode(r.n).length, 12);
    expect(r.n.length, 16);
    expect(await Kayit.fromJson(r.toJson())!.open(key, 'lk1|islem|s|i'), {'t': 5});
  });

  test('kimlikler', () {
    final a = newRecordId();
    expect(a.length, 19);
    expect(int.parse(a.substring(0, 13)), closeTo(DateTime.now().millisecondsSinceEpoch, 5000));
    expect(newItemId() < (1 << 53), isTrue);
    expect(isValidSecret(newSecret()), isTrue);
  });

  test('okul bilgili QR kodu', () {
    const sid = 'AbCdEfGhIjKlMnOpQrStUv';
    final k = parseKeyUri('labkilit://anahtar?ad=Ay%C5%9Fe&k=ABCD-EFGH-JKLM-NPQR&o=$sid&n=12&y=1')!;
    expect((k.name, k.okul, k.no, k.yonetici), ('Ayşe', sid, 12, true));
    final t = parseKeyUri(keyUri('Ali', 'abcdefghjklmnpqr', okul: sid, no: 5))!;
    expect((t.name, t.secret, t.okul, t.no, t.yonetici), ('Ali', 'ABCD-EFGH-JKLM-NPQR', sid, 5, false));
    // Okulun kendi veritabanı; Firebase dışındaki adres kabul edilmez.
    const uri = 'labkilit://anahtar?ad=Ali&k=ABCD-EFGH-JKLM-NPQR&o=$sid&n=5&d=okulum.firebaseio.com';
    expect(parseKeyUri(uri)!.vt, 'okulum.firebaseio.com');
    expect(keyUri('Ali', 'abcdefghjklmnpqr', okul: sid, no: 5, vt: 'okulum.firebaseio.com'), uri);
    expect(parseKeyUri(uri.replaceFirst('okulum.firebaseio.com', 'kotu.com'))!.okul, '');
    // Okul bilgisi bozuksa yalnızca kod anahtarı olarak eklenir.
    final b = parseKeyUri('labkilit://anahtar?ad=X&k=ABCD-EFGH-JKLM-NPQR&o=kisa&n=5')!;
    expect((b.okul, b.no), ('', 0));
  });

  test('bağlantı QR kodu ve anahtarların bulunması', () async {
    const sid = 'AbCdEfGhIjKlMnOpQrStUv';
    const uri = 'labkilit://baglanti?o=$sid&d=okulum.firebaseio.com';
    expect(parseBaglantiUri(uri), (okul: sid, vt: 'okulum.firebaseio.com'));
    expect(parseBaglantiUri(uri.replaceFirst('okulum.firebaseio.com', 'kotu.com')), isNull);
    expect(parseBaglantiUri('labkilit://baglanti?o=$sid'), isNull);
    expect(parseBaglantiUri('labkilit://anahtar?ad=Ali&k=ABCD-EFGH-JKLM-NPQR'), isNull);
    expect(parseKeyUri(uri), isNull);

    const a = 'ABCD-EFGH-JKLM-NPQR', b = 'AAAA-BBBB-CCCC-DDDD', yok = 'EEEE-FFFF-GGGG-HHHH';
    Future<Map<String, String>> rec(String secret, int no, bool y) async =>
        (await Kayit.seal('$no', keyFromSecret(secret), aad('anahtar', sid, '$no'), {'t': '', 'y': y, 'ad': ''})).toJson();
    final ra = await rec(a, 1, false), rb = await rec(b, 2, true);
    const beklenen = {a: (no: 1, yonetici: false), b: (no: 2, yonetici: true)};
    expect(await matchKeys({'1': ra, '2': rb}, sid, [a, b, yok]), beklenen);
    // Firebase ardışık numaraları dizi olarak verir.
    expect(await matchKeys([null, ra, rb], sid, [a, b, yok]), beklenen);
    // Başka numaraya taşınmış kayıt kabul edilmez.
    expect(await matchKeys({'7': ra}, sid, [a]), isEmpty);
    expect(await matchKeys(null, sid, [a]), isEmpty);
  });

  test('bekleyen değişiklikler görünüme eklenir', () {
    final st = <String, dynamic>{
      'duyurular': [
        {'id': 1, 'title': 'eski'}
      ],
      'medya': [
        {'id': 7, 'enabled': true, 'seconds': 10}
      ],
    };
    final v = applyPending(st, [
      {'id': 'a', 'islem': {'tur': 'duyuru_ekle', 'duyuru': {'id': 2, 'title': 'yeni'}}},
      {'id': 'b', 'islem': {'tur': 'duyuru_sil', 'no': 1}},
      {'id': 'c', 'islem': {'tur': 'medya_duzenle', 'no': 7, 'etkin': false, 'sure': null, 'gruplar': null}},
    ]);
    expect((v['duyurular'] as List).map((e) => e['title']), ['yeni']);
    expect((v['medya'] as List).single['enabled'], false);
    // Asıl durum değişmez.
    expect((st['duyurular'] as List).length, 1);
  });

  test('bekleyen ders saatleri günlere göre programı da uygular', () {
    final st = <String, dynamic>{
      'dersler': [],
      'gun_dersleri': {'5': []},
    };
    final eski = applyPending(st, [
      {'id': 'a', 'islem': {'tur': 'ders_saatleri', 'dersler': [{'start_min': 510, 'end_min': 550}]}},
    ]);
    // Eski telefonun işlemi günlere özel programa dokunmaz.
    expect(eski['gun_dersleri'], {'5': []});
    final v = applyPending(st, [
      {
        'id': 'b',
        'islem': {
          'tur': 'ders_saatleri',
          'dersler': [],
          'gunler': {
            '1': [{'start_min': 500, 'end_min': 540}]
          },
        },
      },
    ]);
    expect((v['gun_dersleri'] as Map).keys, ['1']);
  });

  // Rust tarafındaki testle aynı kayıtlar (common/src/bulut.rs: same_mac_keeps_newest_record).
  test('aynı MAC adresli kayıtlardan en yenisi kalır', () {
    Bilgisayar pc(String id, int t, List<String> macs) => Bilgisayar(id, {
          't': t,
          'nics': [for (final m in macs) {'mac': m}],
        });
    const kablo = '00:1A:2B:3C:4D:5E', wifi = '00:1A:2B:3C:4D:5F', rastgele = 'DA:A1:19:00:00:01';
    final kalan = tekKayit([
      pc('eski-hesap', 100, ['00:1a:2b:3c:4d:5e']),
      pc('yeni', 300, [kablo, wifi, rastgele]),
      pc('kurulum', 200, [wifi]),
      pc('rastgele', 50, [rastgele]),
      pc('baska', 10, ['00:1A:2B:00:00:01']),
      pc('kartsiz', 5, []),
    ]);
    expect(kalan.map((p) => p.id), ['yeni', 'rastgele', 'baska', 'kartsiz']);
    expect(kaliciMac('00-1a-2b-3c-4d-5e'), '001A2B3C4D5E');
    expect(kaliciMac('02:1A:2B:3C:4D:5E'), isNull);
    expect(kaliciMac('01:00:5E:00:00:01'), isNull);
    expect(kaliciMac('00:00:00:00:00:00'), isNull);
  });
}
