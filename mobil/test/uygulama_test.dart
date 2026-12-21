import 'package:flutter_test/flutter_test.dart';
import 'package:lab_kilit_mobil/bulut.dart';
import 'package:lab_kilit_mobil/totp.dart';
import 'package:lab_kilit_mobil/uygulama.dart';

Bilgisayar pc(String id, {bool online = true, List<Map>? uygulamalar}) => Bilgisayar(id, {
      'ad': 'PC $id',
      't': online ? unixNow() : 0,
      if (uygulamalar != null) 'uygulamalar': uygulamalar,
    });

void main() {
  final oyun = {'ad': 'Oyun', 'surum': '1.0', 'yayinci': '', 'sessiz': true};
  final tarayici = {'ad': 'Tarayıcı', 'surum': '2', 'yayinci': '', 'sessiz': false};

  test('komut yalnızca uygulamanın kurulu olduğu açık bilgisayarlara gider', () {
    final pcs = [
      pc('1', uygulamalar: [oyun, tarayici]),
      pc('2', uygulamalar: [tarayici]),
      pc('3', online: false, uygulamalar: [oyun]),
      pc('4'),
      pc('5', uygulamalar: [oyun]),
    ];
    final r = kaldirKomut(pcs, ['Oyun']);
    // Rust tarafındaki biçim: common/src/bulut.rs Komut::UygulamaKaldir (testi: app_removal_command_from_phone).
    expect(r.komut, {
      'tur': 'uygulama_kaldir',
      'bilgisayarlar': ['1', '5'],
      'uygulamalar': ['Oyun'],
    });
    expect(r.atlanan.length, 3);
    expect(kaldirKomut(pcs, []).komut, isNull);
    expect(kaldirKomut([pc('4')], ['Oyun']).komut, isNull);
  });

  test('özet bilgisayar sayısını ve sessiz kaldırılabilirliği sayar', () {
    final o = uygulamaOzeti([pc('1', uygulamalar: [oyun, tarayici]), pc('2', uygulamalar: [oyun]), pc('3', online: false, uygulamalar: [oyun])]);
    expect(o.keys.toList(), ['Oyun', 'Tarayıcı']);
    expect(o['Oyun']!.sayi, 2);
    expect(o['Oyun']!.sessiz, 2);
    expect(o['Tarayıcı']!.sessiz, 0);
  });
}
