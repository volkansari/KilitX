// Sınav zamanlaması: common/src/sinav.rs testleriyle aynı senaryolar.

import 'package:flutter_test/flutter_test.dart';
import 'package:lab_kilit_mobil/sinav.dart';

DateTime _t(int gun, int saat, int dk) => DateTime(2027, 1, gun, saat, dk);

/// 5 Ocak 2027 salı, 10:00 – 11:00
Map<String, dynamic> _tek() => {
      'id': 1,
      'title': 'Matematik',
      'groups': <String>[],
      'date': '2027-01-05',
      'days': <int>[],
      'until': null,
      'start_min': 600,
      'end_min': 660,
    };

void main() {
  test('tek seferlik sınav planına göre işler', () {
    final e = _tek();
    expect(sinavAsamasi(e, _t(5, 9, 59)), Asama.bekliyor);
    final o = sinavOturumu(e, _t(5, 10, 30))!;
    expect((o.asama, o.kalan), (Asama.suruyor, 30 * 60));
    expect(sinavAsamasi(e, _t(5, 11, 0)), Asama.bitti);
    expect(sinavAsamasi(e, _t(6, 10, 30)), Asama.bekliyor);
    expect(sinavGecti(e, DateTime(2027, 1, 5)), isFalse);
    expect(sinavGecti(e, DateTime(2027, 1, 6)), isTrue);
  });

  test('haftalık sınav seçilen günlerde ve aralıkta tekrar eder', () {
    final e = {..._tek(), 'days': [2, 3], 'until': '2027-01-13'};
    expect(sinavVar(e, DateTime(2027, 1, 5)), isTrue);
    expect(sinavVar(e, DateTime(2027, 1, 6)), isTrue);
    expect(sinavVar(e, DateTime(2027, 1, 7)), isFalse);
    expect(sinavVar(e, DateTime(2027, 1, 13)), isTrue);
    expect(sinavVar(e, DateTime(2027, 1, 19)), isFalse);
    expect(sinavVar(e, DateTime(2026, 12, 30)), isFalse);
    expect(sonrakiGun(e, DateTime(2027, 1, 7)), DateTime(2027, 1, 12));
  });

  test('durdurma süreyi dondurur, devam bitişi uzatır', () {
    var e = sinavDurdur(_tek(), _t(5, 10, 20));
    final o = sinavOturumu(e, _t(5, 10, 50))!;
    expect((o.asama, o.kalan), (Asama.durdu, 40 * 60));
    expect(sinavAsamasi(e, _t(5, 11, 30)), Asama.durdu);
    e = sinavDevam(e, _t(5, 10, 50));
    final d = sinavOturumu(e, _t(5, 10, 50))!;
    expect((d.asama, d.bitis), (Asama.suruyor, _t(5, 11, 30)));
    e = sinavBitir(e, _t(5, 11, 0));
    expect(sinavAsamasi(e, _t(5, 11, 0)), Asama.bitti);
    expect(sinavOturumu(e, _t(5, 11, 10)), isNull);
    // Tekrar eden sınavın sonraki haftası yine plana göre işler.
    final w = {...e, 'days': [2]};
    expect(sinavOturumu(w, _t(12, 10, 30))!.asama, Asama.suruyor);
  });

  test('erken başlatma planlanan bitişi korur, plan dışında süre kadar sürer', () {
    expect(sinavOturumu(sinavBaslat(_tek(), _t(5, 9, 40)), _t(5, 9, 41))!.bitis, _t(5, 11, 0));
    var e = sinavBaslat(_tek(), _t(6, 14, 0));
    expect(sinavOturumu(e, _t(6, 14, 1))!.bitis, _t(6, 15, 0));
    e = sinavBitir(e, _t(6, 14, 10));
    expect(sinavOturumu(e, _t(6, 14, 11)), isNull);
    e = sinavBaslat(e, _t(6, 14, 20));
    expect(sinavOturumu(e, _t(6, 14, 21))!.bitis, _t(6, 15, 20));
  });

  test('gece yarısını aşan oturum sürer; kayıt biçimi panelinkiyle aynı', () {
    final e = sinavBaslat(_tek(), _t(5, 23, 30));
    expect(sinavOturumu(e, _t(6, 0, 10))!.kalan, 20 * 60);
    final run = e['run'] as Map;
    expect(run['date'], '2027-01-05');
    expect(run['start'], '2027-01-05T23:30:00');
    expect(run['end'], '2027-01-06T00:30:00');
    expect(run['finished'], isFalse);
    expect(kalanMetni(3909), '1:05:09');
    expect(kalanMetni(127), '02:07');
  });
}
