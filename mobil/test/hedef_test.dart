import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lab_kilit_mobil/bulut.dart';
import 'package:lab_kilit_mobil/totp.dart';
import 'package:lab_kilit_mobil/hedef.dart';
import 'package:lab_kilit_mobil/yonetim.dart';

Bilgisayar _pc(String id, String ad, String grup, {String surum = '1.23.0'}) =>
    Bilgisayar(id, {'ad': ad, 'grup': grup, 'kilitli': true, 'surum': surum, 't': unixNow()});

/// Ağ yerine sabit bilgisayar listesi; gönderilen komutları saklar.
class _SahteOkul implements Okul {
  _SahteOkul(this.pcs);
  final List<Bilgisayar> pcs;
  final List<Map<String, dynamic>> komutlar = [];

  @override
  bool get admin => true;
  @override
  String get teacher => 'Yönetici';
  @override
  Future<List<Bilgisayar>> computers() async => pcs;
  @override
  Future<void> command(Map<String, dynamic> komut) async => komutlar.add(komut);
  @override
  dynamic noSuchMethod(Invocation i) => super.noSuchMethod(i);
}

void main() {
  final pc7 = HedefPc.canli(_pc('pc7', 'Tahta 11-B', '11-B'));

  // common/src/bulut.rs `mixed_targets_from_phone` aynı metinleri çözer.
  test('komut hedefi', () {
    expect(jsonEncode(komutHedefi({pc7.hedef, '10-A'})), '["10-A","@pc:pc7|Tahta 11-B"]');
    // Tek sınıf eski biçimde gider: 1.22 ve öncesi de uygular.
    expect(komutHedefi({'10-A'}), '10-A');
    expect(komutHedefi({pc7.hedef}), ['@pc:pc7|Tahta 11-B']);
    expect(hedefMetni(null), 'tüm bilgisayarlar');
    expect(hedefMetni(['10-A', pc7.hedef, '']), '10-A, Tahta 11-B, grupsuz');
  });

  test('kapsam ve öğretmen kuralı', () {
    expect(kapsar({'10-a'}, 'pc1', '10-A'), isTrue);
    expect(kapsar({pc7.hedef}, 'pc7', 'x'), isTrue);
    expect(kapsar({pc7.hedef}, 'pc8', '11-B'), isFalse);
    expect(secimDegistir({'10-A'}, '11-B', true), {'10-A', '11-B'});
    expect(secimDegistir({'10-A'}, '11-B', true, tekSinif: true), {'11-B'});
    expect(secimDegistir({'10-A'}, pc7.hedef, true, tekSinif: true), {pc7.hedef});
    // Adı değişen bilgisayar da kimliğiyle seçimden çıkar.
    expect(secimDegistir({'@pc:pc7|eski ad'}, pc7.hedef, false), isEmpty);
    expect([secimDesteklemez('1.22.0'), secimDesteklemez('1.23.0'), secimDesteklemez('2.0.0')], [true, false, false]);
  });

  testWidgets('grup ve bilgisayar ayrı ayrı seçilir', (tester) async {
    var secili = <String>{};
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: StatefulBuilder(
          builder: (_, set) => HedefSecici(gruplar: const ['10-A', '11-B'], pcs: [pc7], secili: secili, onChanged: (s) => set(() => secili = s)),
        ),
      ),
    ));
    expect(find.text('Hedef: tüm bilgisayarlar'), findsOneWidget);
    await tester.tap(find.text('10-A'));
    await tester.pump();
    await tester.tap(find.text('Tahta 11-B · 11-B'));
    await tester.pump();
    expect(secili, {'10-A', pc7.hedef});
    expect(find.text('Hedef: 10-A, Tahta 11-B'), findsOneWidget);
    await tester.tap(find.text('10-A'));
    await tester.pump();
    expect(secili, {pc7.hedef});
  });

  testWidgets('sınıflar ekranında işaretlenenler birlikte kilitlenir', (tester) async {
    tester.view.physicalSize = const Size(400, 1400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final okul = _SahteOkul([_pc('pc1', 'Tahta 10-A', '10-A'), _pc('pc7', 'Tahta 11-B', '11-B'), _pc('pc8', 'Yedek', '11-B', surum: '1.22.0')]);
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: SiniflarView(okul: okul, state: null))));
    await tester.pump();
    Finder kutu(String ad) => find.byWidgetPredicate((w) => w is Checkbox && w.semanticLabel == ad);
    await tester.tap(kutu('10-A'));
    await tester.pump();
    await tester.tap(find.text('11-B'));
    await tester.pumpAndSettle();
    await tester.tap(kutu('Tahta 11-B'));
    await tester.pump();
    expect(find.textContaining('Seçilen (2 bilgisayar)'), findsOneWidget);
    expect(find.textContaining('1.23 gerekir'), findsNothing);
    await tester.tap(find.text('Kilitle').last);
    await tester.pumpAndSettle(const Duration(seconds: 1), EnginePhase.sendSemanticsUpdate, const Duration(seconds: 8));
    expect(okul.komutlar.single, {
      'tur': 'kilitle',
      'grup': ['10-A', '@pc:pc7|Tahta 11-B'],
    });
    await tester.tap(kutu('Yedek'));
    await tester.pump();
    expect(find.textContaining('1.23 gerekir'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 15));
  });
}
