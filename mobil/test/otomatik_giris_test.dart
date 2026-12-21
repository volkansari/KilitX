import 'package:flutter_test/flutter_test.dart';
import 'package:lab_kilit_mobil/bulut.dart';
import 'package:lab_kilit_mobil/otomatik_giris.dart';
import 'package:lab_kilit_mobil/totp.dart';

Bilgisayar pc(String id, {bool online = true, Map? durum}) => Bilgisayar(id, {
      'ad': 'PC $id',
      't': online ? unixNow() : 0,
      if (durum != null) 'otomatik_giris': durum,
    });

void main() {
  final linux = {'hesaplar': ['ogrenci', 'yonetici'], 'hesap': '', 'sifre_gerekir': false, 'hata': ''};
  final windows = {'hesaplar': ['Ogrenci'], 'hesap': 'Ogrenci', 'sifre_gerekir': true, 'hata': ''};

  test('komut yalnızca ayarlanabilen ve hesabı olan bilgisayarlara gider', () {
    final pcs = [
      pc('1', durum: linux),
      pc('2', durum: windows),
      pc('3', online: false, durum: linux),
      pc('4'),
      pc('5', durum: {...linux, 'hata': 'giriş yöneticisi tanınmadı'}),
      pc('6', durum: {'hesaplar': ['baska'], 'hesap': '', 'sifre_gerekir': false, 'hata': ''}),
    ];
    final r = otomatikKomut(pcs, 'ogrenci', 'gizli');
    // Rust tarafındaki biçim: common/src/bulut.rs Komut::OtomatikGiris (testi: auto_login_command_from_phone).
    expect(r.komut, {
      'tur': 'otomatik_giris',
      'bilgisayarlar': ['1', '2'],
      'ayar': {'hesap': 'ogrenci', 'sifre': 'gizli'},
    });
    expect(r.atlanan.length, 4);
    // Kapatmada şifre gönderilmez ve hesap aranmaz.
    final k = otomatikKomut(pcs, '', 'gizli').komut!;
    expect(k['bilgisayarlar'], ['1', '2', '6']);
    expect(k['ayar'], {'hesap': '', 'sifre': ''});
    expect(otomatikKomut([pc('4')], 'ogrenci', '').komut, isNull);
  });

  test('ortak hesaplar sayılır', () {
    expect(ortakHesaplar([pc('1', durum: linux), pc('2', durum: linux), pc('3', durum: windows)]), {'Ogrenci': 1, 'ogrenci': 2, 'yonetici': 2});
  });
}
