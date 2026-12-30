; KilitX - Windows kurulum programı (Inno Setup 6.3+)
;
; Derleme (depo kökünden, önce: cargo build --release --workspace):
;   iscc /DAppVersion=1.0.0 installer\kilitx.iss
; Çıktı: dist\KilitX-Setup-<sürüm>-x64.exe
;
; 32 bit (önce: cargo build --release --workspace --target i686-pc-windows-msvc):
;   iscc /DAppVersion=1.0.0 /DArch=x86 /DBinDir=..\target\i686-pc-windows-msvc\release installer\kilitx.iss
; Çıktı: dist\KilitX-Setup-<sürüm>-x86.exe
;
; Sessiz kurulum örnekleri:
;   KilitX-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /COMPONENTS=istemci /SUNUCU=192.168.1.10 /GRUP=10-A
;   KilitX-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /COMPONENTS=yonetim
; /AD="Tahta 10-A": bilgisayarın KilitX'te görünecek adı (paneldeki adı da günceller).
; /SUNUCU verilmezse istemci yönetim bilgisayarını ağda otomatik bulur.
;
; Otomatik giriş (öğrenci bilgisayarı Windows şifresi sormadan açılır; ilk kurulumda varsayılan açık):
;   /OTOMATIKGIRIS=1 /OTOMATIKGIRISKULLANICI=ogrenci /OTOMATIKGIRISSIFRE=...   ayarla
;   /OTOMATIKGIRIS=0                                                         dokunma
;   /OTOMATIKGIRISKULLANICI verilmezse bilgisayarın adı, hesap ve şifre bir pencerede sorulur (ekransız uzak
;   dağıtımda sorulamaz: otomatik giriş ayarlanmaz).
; Sessiz güncellemelerde (önceki kurulum varsa) parametre verilmezse ayar değişmez.
;
; Anahtarlar (panelin Kurulum penceresinin oluşturduğu paketteki dosya; ağ yokken de açılabilsin):
;   /ANAHTARLAR=\\sunucu\paylasim\anahtarlar.lkp

#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#define AppName "KilitX"
#ifndef Arch
  #define Arch "x64"
#endif
#ifndef BinDir
  #define BinDir "..\target\release"
#endif

[Setup]
AppId={{6F1C7E2A-4B8D-4E6A-9C3B-1A2D5E7F9B10}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=KilitX
; Önceki klasör [Code] içinde bulunur: 1.20 ve öncesinin "LabKilit" klasörü yerine yanındaki "KilitX" önerilir,
; elle seçilmiş başka bir klasör korunur.
DefaultDirName={code:DefaultDir}
UsePreviousAppDir=no
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=admin
#if Arch == "x64"
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
OutputDir=..\dist
OutputBaseFilename=KilitX-Setup-{#AppVersion}-{#Arch}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
LicenseFile=..\LICENSE
SetupIconFile=..\assets\ikon\kilitx.ico
UninstallDisplayIcon={app}\kilitx-yonetim.exe
UninstallDisplayName={#AppName}
CloseApplications=yes

[Languages]
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"

[Types]
Name: "ogretmen"; Description: "Öğretmen / yönetim bilgisayarı"
Name: "ogrenci"; Description: "Öğrenci bilgisayarı"
Name: "tam"; Description: "Tam kurulum (yönetim + istemci)"
Name: "ozel"; Description: "Özel kurulum"; Flags: iscustom

[Components]
Name: "yonetim"; Description: "Yönetim paneli (kilitx-yonetim)"; Types: ogretmen tam
Name: "istemci"; Description: "Öğrenci istemcisi (kilitx-istemci, kilit ekranı)"; Types: ogrenci tam
; AKAC eklentisi: yalnızca anfinin bağlı olduğu bilgisayarda elle seçilir.
#define AkacExe AddBackslash(SourcePath) + BinDir + "\akac.exe"
#if FileExists(AkacExe)
Name: "akac"; Description: "AKAC eklentisi (USB anfi açma kapama cihazı bu bilgisayara takılıysa)"
#endif

[Tasks]
Name: "guvenlikduvari"; Description: "Güvenlik duvarında gerekli portlara izin ver"; GroupDescription: "Ağ:"
Name: "gonderkisayol"; Description: "Masaüstüne KilitX kısayolu koy"; GroupDescription: "İstemci:"; Components: istemci
Name: "masaustu"; Description: "Masaüstüne yönetim paneli kısayolu koy"; GroupDescription: "Yönetim:"; Components: yonetim

[Files]
Source: "{#BinDir}\kilitx-yonetim.exe"; DestDir: "{app}"; Components: yonetim; Flags: ignoreversion
Source: "{#BinDir}\kilitx-istemci.exe"; DestDir: "{app}"; Components: istemci; Flags: ignoreversion
; KilitX servisi (uzaktan güncelleme, çevrimdışı mobil kod): SYSTEM olarak ayrı adlı kopyadan çalışır,
; böylece güncelleme sırasında kilitx-istemci.exe kilitli kalmaz.
Source: "{#BinDir}\kilitx-istemci.exe"; DestDir: "{app}"; DestName: "kilitx-servis.exe"; Components: istemci; Flags: ignoreversion
; Yönetim panelindeki "Kurulum" penceresinin öğrenci paketi oluşturabilmesi için istemcinin bir kopyası
Source: "{#BinDir}\kilitx-istemci.exe"; DestDir: "{app}\dagitim"; Components: yonetim and not istemci; Flags: ignoreversion
; Kilit ekranında video oynatmak için ffmpeg (derleme klasöründe varsa eklenir; CI x64 için indirir).
#define FfmpegExe AddBackslash(SourcePath) + BinDir + "\ffmpeg.exe"
#if FileExists(FfmpegExe)
Source: "{#BinDir}\ffmpeg.exe"; DestDir: "{app}"; Components: istemci; Flags: ignoreversion
Source: "{#BinDir}\ffmpeg.exe"; DestDir: "{app}\dagitim"; Components: yonetim and not istemci; Flags: ignoreversion
Source: "{#BinDir}\ffmpeg-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
#endif
#if FileExists(AkacExe)
Source: "{#BinDir}\akac.exe"; DestDir: "{app}\eklentiler\akac"; Components: istemci and akac; Flags: ignoreversion
Source: "..\eklentiler\akac\eklenti.json"; DestDir: "{app}\eklentiler\akac"; Components: istemci and akac; Flags: ignoreversion
#endif
#if FileExists(AkacExe)
; Panelin eklenti kitaplığı: AKAC öğrenci bilgisayarlarına buradan uzaktan kurulur.
Source: "{#BinDir}\akac.exe"; DestDir: "{app}\hazir-eklentiler\akac"; Components: yonetim; Flags: ignoreversion
Source: "..\eklentiler\akac\eklenti.json"; DestDir: "{app}\hazir-eklentiler\akac"; Components: yonetim; Flags: ignoreversion
#endif
Source: "..\README.md"; DestDir: "{app}"; DestName: "BENIOKU.md"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; 1.29 ve öncesi: yönetim panelinin eski adı
Type: files; Name: "{app}\lab-yonetim.exe"
; 1.24 ve öncesi: istemcinin eski adı
Type: files; Name: "{app}\lab-istemci.exe"
Type: files; Name: "{app}\dagitim\lab-istemci.exe"
; Proje adı Lab Kilit -> KilitX: eski adlı kısayolları temizle
Type: files; Name: "{autodesktop}\Lab Kilit Yönetim.lnk"
Type: files; Name: "{commondesktop}\Lab Kilit Dosya Gönder.lnk"
Type: files; Name: "{group}\Lab Kilit Yönetim.lnk"
Type: files; Name: "{group}\Lab Kilit Yönetim (konsol).lnk"
Type: files; Name: "{group}\Lab Kilit Dosya Gönder.lnk"
Type: files; Name: "{group}\Lab Kilit Kaldır.lnk"
; 1.20 ve öncesi: servisin eski adlı kopyası (elle seçilmiş klasörde kalır)
Type: files; Name: "{app}\lab-kilit-servis.exe"
; 1.19 ve öncesi: öğrenci bilgisayarından dosya gönderme kaldırıldı
Type: files; Name: "{commondesktop}\KilitX Dosya Gönder.lnk"
Type: files; Name: "{group}\KilitX Dosya Gönder.lnk"

[Icons]
Name: "{group}\KilitX Yönetim"; Filename: "{app}\kilitx-yonetim.exe"; Components: yonetim
Name: "{group}\KilitX Yönetim (konsol)"; Filename: "{app}\kilitx-yonetim.exe"; Parameters: "--konsol"; Components: yonetim
Name: "{autodesktop}\KilitX Yönetim"; Filename: "{app}\kilitx-yonetim.exe"; Components: yonetim; Tasks: masaustu
Name: "{group}\KilitX"; Filename: "{app}\kilitx-istemci.exe"; Parameters: "pencere"; Components: istemci
Name: "{commondesktop}\KilitX"; Filename: "{app}\kilitx-istemci.exe"; Parameters: "pencere"; Components: istemci; Tasks: gonderkisayol
Name: "{group}\KilitX Kaldır"; Filename: "{uninstallexe}"

[Registry]
; İstemci her kullanıcının oturumunda başlar; bu bir seçenek değildir (yoksa diğer hesaplar kilitsiz kalır).
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "LabKilit"; Flags: deletevalue; Components: istemci
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "KilitX"; ValueData: """{app}\kilitx-istemci.exe"""; Flags: uninsdeletevalue; Components: istemci

[Run]
; Güvenlik duvarı: önce eski kurallar (1.20 ve öncesinde "LabKilit ...") silinir, sonra eklenir (yeniden kurulumda çift kural oluşmaz).
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LabKilit TCP"""; Flags: runhidden; Components: yonetim; Tasks: guvenlikduvari
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LabKilit UDP"""; Flags: runhidden; Components: yonetim; Tasks: guvenlikduvari
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LabKilit Dosya"""; Flags: runhidden; Components: istemci; Tasks: guvenlikduvari
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""KilitX TCP"""; Flags: runhidden; Components: yonetim; Tasks: guvenlikduvari
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""KilitX UDP"""; Flags: runhidden; Components: yonetim; Tasks: guvenlikduvari
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""KilitX TCP"" dir=in action=allow protocol=TCP localport=7877,7878,7883"; Flags: runhidden; Components: yonetim; Tasks: guvenlikduvari; StatusMsg: "Güvenlik duvarı ayarlanıyor..."
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""KilitX UDP"" dir=in action=allow protocol=UDP localport=7879"; Flags: runhidden; Components: yonetim; Tasks: guvenlikduvari
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""KilitX Dosya"""; Flags: runhidden; Components: istemci; Tasks: guvenlikduvari
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""KilitX Dosya"" dir=in action=allow protocol=TCP localport=7880"; Flags: runhidden; Components: istemci; Tasks: guvenlikduvari
; KilitX servisini zamanlanmış görev olarak kaydet ve başlat (açılışta, SYSTEM)
Filename: "{app}\kilitx-servis.exe"; Parameters: "servis-kur"; Flags: runhidden; Components: istemci; StatusMsg: "KilitX servisi kuruluyor..."
; Kurulum bitince
Filename: "{app}\kilitx-yonetim.exe"; Description: "KilitX Yönetim panelini başlat"; Flags: postinstall nowait skipifsilent runasoriginaluser; Components: yonetim
; Panelden yapılan güncellemede (/PANELIBASLAT=1) kurulum bitince panel yeniden açılır.
Filename: "{app}\kilitx-yonetim.exe"; Flags: nowait runasoriginaluser; Components: yonetim; Check: PanelBaslat
Filename: "{app}\kilitx-istemci.exe"; Description: "KilitX istemcisini şimdi başlat"; Flags: postinstall nowait skipifsilent runasoriginaluser unchecked; Components: istemci

[UninstallRun]
; Yalnızca KilitX'in açtığı otomatik girişi kapatır.
Filename: "{app}\kilitx-servis.exe"; Parameters: "otomatik-giris-kaldir"; Flags: runhidden skipifdoesntexist; RunOnceId: "OtomatikGiris"
Filename: "{app}\kilitx-servis.exe"; Parameters: "servis-kaldir"; Flags: runhidden skipifdoesntexist; RunOnceId: "Servis"
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im kilitx-servis.exe"; Flags: runhidden; RunOnceId: "KillServis"
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im kilitx-istemci.exe"; Flags: runhidden; RunOnceId: "KillIstemci"
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im lab-istemci.exe"; Flags: runhidden; RunOnceId: "KillEskiIstemci"
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im kilitx-yonetim.exe"; Flags: runhidden; RunOnceId: "KillYonetim"
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im lab-yonetim.exe"; Flags: runhidden; RunOnceId: "KillEskiYonetim"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""KilitX TCP"""; Flags: runhidden; RunOnceId: "FwTcp"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""KilitX UDP"""; Flags: runhidden; RunOnceId: "FwUdp"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""KilitX Dosya"""; Flags: runhidden; RunOnceId: "FwDosya"

[UninstallDelete]
Type: files; Name: "{app}\kurulum.json"
Type: dirifempty; Name: "{app}\dagitim"
Type: filesandordirs; Name: "{app}\eklentiler"

[Code]
var
  ServerPage: TInputQueryWizardPage;
  AutoLoginPage: TInputQueryWizardPage;
  AutoLoginCheck: TNewCheckBox;
  GorevDurdu: Boolean;
  AutoLoginUser: TNewComboBox;
  AutoLoginWasInstalled: Boolean;
  { 1.20 ve öncesinin program klasörü ("...\LabKilit"); yoksa boş }
  OldDir: String;

function SetEnvironmentVariable(lpName: String; lpValue: String): BOOL;
  external 'SetEnvironmentVariableW@kernel32.dll stdcall';
function LogonUser(User, Domain, Password: String; LogonType, Provider: DWORD; var Token: THandle): BOOL;
  external 'LogonUserW@advapi32.dll stdcall';
function CloseHandle(Handle: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

{ Kurulum klasörü. Önceki kurulum "LabKilit" adlı klasördeyse yanındaki "KilitX" seçilir ve eski klasör
  kurulumun sonunda temizlenir (RemoveOldDir). }
function DefaultDir(Param: String): String;
var
  Prev: String;
begin
  Result := ExpandConstant('{autopf}\KilitX');
  Prev := '';
  RegQueryStringValue(HKLM, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F1C7E2A-4B8D-4E6A-9C3B-1A2D5E7F9B10}_is1',
    'Inno Setup: App Path', Prev);
  Prev := RemoveBackslashUnlessRoot(Prev);
  if Prev <> '' then
  begin
    if CompareText(ExtractFileName(Prev), 'LabKilit') = 0 then
    begin
      OldDir := Prev;
      Result := AddBackslash(ExtractFileDir(Prev)) + 'KilitX';
    end
    else
      Result := Prev;
  end
  { Panelin kur.bat paketiyle kurulmuş (kurulum kaydı yok) }
  else if FileExists(ExpandConstant('{autopf}\LabKilit\lab-istemci.exe')) then
    OldDir := ExpandConstant('{autopf}\LabKilit');
end;

{ Eski klasördeki ayarları ve elle konmuş ffmpeg'i yeni klasöre alır, KilitX'in kendi dosyalarını siler.
  Kullanıcının koyduğu başka dosya varsa klasör kalır. }
procedure RemoveOldDir;
var
  Names: TArrayOfString;
  I, Code: Integer;
begin
  if (OldDir = '') or (CompareText(OldDir, RemoveBackslashUnlessRoot(ExpandConstant('{app}'))) = 0) then
    exit;
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im lab-kilit-servis.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  if WizardIsComponentSelected('istemci') then
  begin
    if FileExists(OldDir + '\kurulum.json') and not FileExists(ExpandConstant('{app}\kurulum.json')) then
      if not CopyFile(OldDir + '\kurulum.json', ExpandConstant('{app}\kurulum.json'), True) then
      begin
        Log('kurulum.json taşınamadı; eski klasör bırakıldı.');
        exit;
      end;
    if FileExists(OldDir + '\ffmpeg.exe') and not FileExists(ExpandConstant('{app}\ffmpeg.exe')) then
      CopyFile(OldDir + '\ffmpeg.exe', ExpandConstant('{app}\ffmpeg.exe'), True);
  end;
  SetArrayLength(Names, 14);
  Names[0] := 'lab-yonetim.exe';
  Names[1] := 'lab-istemci.exe';
  Names[2] := 'lab-kilit-servis.exe';
  Names[3] := 'ffmpeg.exe';
  Names[4] := 'ffmpeg-LICENSE.txt';
  Names[5] := 'BENIOKU.md';
  Names[6] := 'LICENSE';
  Names[7] := 'kurulum.json';
  Names[8] := 'dagitim\lab-istemci.exe';
  Names[9] := 'dagitim\ffmpeg.exe';
  Names[10] := 'unins000.exe';
  Names[11] := 'unins000.dat';
  Names[12] := 'unins000.msg';
  Names[13] := 'kilitx-servis.exe';
  for I := 0 to GetArrayLength(Names) - 1 do
    DeleteFile(OldDir + '\' + Names[I]);
  RemoveDir(OldDir + '\dagitim');
  if not RemoveDir(OldDir) then
    Log('Eski klasör boş değil, bırakıldı: ' + OldDir);
end;

{ Önceki bir KilitX kurulumu var mı? (güncellemede otomatik giriş ayarına dokunulmaz) }
function IsUpgrade: Boolean;
begin
  Result := RegKeyExists(HKLM, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F1C7E2A-4B8D-4E6A-9C3B-1A2D5E7F9B10}_is1')
    or RegKeyExists(HKLM64, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F1C7E2A-4B8D-4E6A-9C3B-1A2D5E7F9B10}_is1');
end;

{ Bu bilgisayardaki etkin yerel hesapları listeye ekler. Okunamazsa liste boş kalır, hesap adı elle yazılır. }
procedure FillAccounts;
var
  Locator, Service, Items: Variant;
  I, Count: Integer;
  Name: String;
begin
  AutoLoginUser.Sorted := True;
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\CIMV2');
    Items := Service.ExecQuery('SELECT Name FROM Win32_UserAccount WHERE LocalAccount = True AND Disabled = False');
    Count := Items.Count;
    for I := 0 to Count - 1 do
    begin
      Name := Items.ItemIndex(I).Name;
      AutoLoginUser.Items.Add(Name);
    end;
  except
    Log('Hesaplar listelenemedi: ' + GetExceptionMessage);
  end;
end;

{ Önceden seçili hesap: parametre, KilitX'in daha önce ayarladığı hesap ya da kurulumu yapan kullanıcı. }
function InitialAccount: String;
var
  S: String;
  P: Integer;
begin
  Result := ExpandConstant('{param:OTOMATIKGIRISKULLANICI|}');
  if Result <> '' then
    exit;
  Result := ExpandConstant('{username}');
  if RegQueryStringValue(HKLM, 'SOFTWARE\KilitX', 'OtomatikGiris', S) and (S <> '') then
  begin
    { "BİLGİSAYAR\hesap": yerel hesap listedeki gibi yalnızca adıyla gösterilir. }
    P := Pos('\', S);
    if CompareText(Copy(S, 1, P - 1), GetComputerNameString) = 0 then
      S := Copy(S, P + 1, Length(S));
    Result := S;
  end;
end;

{ Hesap seçildiyse otomatik giriş isteniyordur. }
procedure AccountChanged(Sender: TObject);
begin
  AutoLoginCheck.Checked := True;
end;

procedure InitializeWizard;
begin
  AutoLoginWasInstalled := IsUpgrade;
  ServerPage := CreateInputQueryPage(wpSelectTasks,
    'İstemci ayarları',
    'Öğrenci bilgisayarı hangi yönetim bilgisayarına bağlansın?',
    'Sunucu adresini boş bırakırsanız istemci yönetim bilgisayarını yerel ağda otomatik bulur. ' +
    'Yönetim bilgisayarı farklı bir alt ağdaysa IP adresini yazın. Grup (sınıf) isteğe bağlıdır; ' +
    'öğretmen daha sonra panelden de atayabilir.');
  ServerPage.Add('Yönetim bilgisayarı adresi (ör. 192.168.1.10):', False);
  ServerPage.Add('Grup / sınıf (ör. 10-A):', False);
  ServerPage.Add('Bilgisayarın adı (ör. Tahta 10-A; boş: değişmesin):', False);
  ServerPage.Values[2] := ExpandConstant('{param:AD|}');
  ServerPage.Values[0] := ExpandConstant('{param:SUNUCU|}');
  ServerPage.Values[1] := ExpandConstant('{param:GRUP|}');

  AutoLoginPage := CreateInputQueryPage(ServerPage.ID,
    'Otomatik giriş',
    'Bilgisayar hangi kullanıcıyla otomatik açılsın?',
    'Bilgisayar açılınca Windows şifre sormadan seçtiğiniz hesapla oturum açar ve KilitX ekranı kilitler. ' +
    'Hesabın şifresi varsa yazın (şifresizse boş bırakın). Şifre doğrulanır ve kayıt defterine düz metin ' +
    'yazılmaz, Windows''un korumalı LSA deposunda saklanır. KilitX kaldırılınca otomatik giriş kapanır.');
  AutoLoginPage.Add('Kullanıcı hesabı (listeden seçin ya da yazın):', False);
  AutoLoginPage.Add('Şifre:', True);
  { Hesap kutusunun yerine açılır liste }
  AutoLoginUser := TNewComboBox.Create(AutoLoginPage);
  AutoLoginUser.Parent := AutoLoginPage.Surface;
  AutoLoginUser.SetBounds(AutoLoginPage.Edits[0].Left, AutoLoginPage.Edits[0].Top, AutoLoginPage.Edits[0].Width, AutoLoginPage.Edits[0].Height);
  AutoLoginUser.Style := csDropDown;
  AutoLoginUser.TabOrder := AutoLoginPage.Edits[0].TabOrder;
  AutoLoginPage.Edits[0].Visible := False;
  AutoLoginPage.PromptLabels[0].FocusControl := AutoLoginUser;
  if not WizardSilent then
    FillAccounts;
  AutoLoginUser.Text := InitialAccount;
  AutoLoginPage.Values[1] := ExpandConstant('{param:OTOMATIKGIRISSIFRE|}');
  AutoLoginCheck := TNewCheckBox.Create(AutoLoginPage);
  AutoLoginCheck.Parent := AutoLoginPage.Surface;
  AutoLoginCheck.Top := AutoLoginPage.Edits[1].Top + AutoLoginPage.Edits[1].Height + ScaleY(16);
  AutoLoginCheck.Width := AutoLoginPage.SurfaceWidth;
  AutoLoginCheck.Height := ScaleY(20);
  AutoLoginCheck.Caption := 'Otomatik girişi aç';
  { Yeni kurulumda varsayılan açık; güncellemede mevcut ayar korunur (işaretlenirse yeniden ayarlanır). }
  AutoLoginCheck.Checked := not AutoLoginWasInstalled;
  AutoLoginUser.OnChange := @AccountChanged;
end;

{ Hesap ve şifre hemen denenir: yanlışsa kurulum bitmeden düzeltilebilir. }
function CheckAccount: Boolean;
var
  User, Domain, Password: String;
  P, Err: Integer;
  Token: THandle;
begin
  Result := False;
  User := Trim(AutoLoginUser.Text);
  Password := AutoLoginPage.Values[1];
  if User = '' then
  begin
    MsgBox('Otomatik giriş için bir kullanıcı hesabı seçin ya da "Otomatik girişi aç" işaretini kaldırın.', mbError, MB_OK);
    exit;
  end;
  Domain := '.';
  P := Pos('\', User);
  if P > 0 then
  begin
    Domain := Copy(User, 1, P - 1);
    User := Copy(User, P + 1, Length(User));
  end;
  { 2: etkileşimli oturum, 0: varsayılan sağlayıcı }
  if LogonUser(User, Domain, Password, 2, 0, Token) then
  begin
    CloseHandle(Token);
    Result := True;
    exit;
  end;
  Err := DLLGetLastError;
  { 1327: şifresiz hesap bu yolla doğrulanamaz ama otomatik giriş çalışır. }
  Result := (Err = 1327) and (Password = '');
  if not Result then
    if Err = 1326 then
      MsgBox('"' + User + '" hesabının şifresi yanlış ya da böyle bir hesap yok. Windows''ta PIN kullanılıyorsa PIN''i değil hesabın şifresini yazın.', mbError, MB_OK)
    else
      MsgBox('"' + User + '" hesabı doğrulanamadı: ' + SysErrorMessage(Err), mbError, MB_OK);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID = AutoLoginPage.ID) and AutoLoginCheck.Checked and not WizardSilent then
    Result := CheckAccount;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := ((PageID = ServerPage.ID) or (PageID = AutoLoginPage.ID)) and not WizardIsComponentSelected('istemci');
end;

{ Otomatik giriş ayarlansın mı? Sessiz kurulumda: /OTOMATIKGIRIS=1 açar, =0 dokunmaz; verilmezse
  yalnızca ilk kurulumda açılır (panelden yapılan uzaktan güncellemeler ayarı değiştirmez). }
function AutoLoginWanted: Boolean;
var
  P: String;
begin
  if WizardSilent then
  begin
    P := ExpandConstant('{param:OTOMATIKGIRIS|}');
    if P = '' then
      Result := not AutoLoginWasInstalled
    else
      Result := P = '1';
  end
  else
    Result := AutoLoginCheck.Checked;
end;

{ /ANAHTARLAR=<dosya>: panelin Kurulum penceresinde oluşturulan anahtarlar.lkp (panel anahtarı ve
  kilit açma anahtarları) KilitX servisinin korumalı klasörüne aktarılır. }
procedure ImportKeys;
var
  F: String;
  Code: Integer;
begin
  F := ExpandConstant('{param:ANAHTARLAR|}');
  if F = '' then
    exit;
  if not FileExists(F) then
  begin
    Log('Anahtar dosyası bulunamadı: ' + F);
    if not WizardSilent then
      MsgBox('Anahtar dosyası bulunamadı: ' + F, mbError, MB_OK);
    exit;
  end;
  if not Exec(ExpandConstant('{app}\kilitx-servis.exe'), 'anahtar-yukle "' + F + '"', '',
              SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    Log(Format('Anahtarlar aktarılamadı (çıkış kodu %d).', [Code]));
end;

{ Bilgisayarın adı: istemci bir kez uygular, panel de kendi kaydını günceller. }
procedure SaveName;
var
  Name: String;
  Code: Integer;
begin
  Name := Trim(ServerPage.Values[2]);
  StringChangeEx(Name, '"', '', True);
  StringChangeEx(Name, '\', '', True);
  if Name = '' then
    exit;
  if not Exec(ExpandConstant('{app}\kilitx-servis.exe'), 'kurulum-adi "' + Name + '"', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    Log(Format('Bilgisayarın adı kaydedilemedi (çıkış kodu %d).', [Code]));
end;

procedure SetupAutoLogin;
var
  User, Ask: String;
  Code: Integer;
begin
  { Sessiz kurulumda hesap verilmediyse kurulumu yapan hesap varsayılmaz: pencerede sorulur. }
  if WizardSilent and (ExpandConstant('{param:OTOMATIKGIRISKULLANICI|}') = '') then
  begin
    Ask := 'kurulum-sor hesap';
    if Trim(ServerPage.Values[2]) = '' then
      Ask := Ask + ' ad';
    if not Exec(ExpandConstant('{app}\kilitx-servis.exe'), Ask, '', SW_SHOWNORMAL, ewWaitUntilTerminated, Code) or (Code <> 0) then
      Log(Format('Otomatik giriş hesabı seçilmedi (çıkış kodu %d).', [Code]));
    exit;
  end;
  User := Trim(AutoLoginUser.Text);
  if (User = '') or (CompareText(User, 'SYSTEM') = 0) then
  begin
    Log('Otomatik giriş: kullanıcı yok, ayarlanmadı.');
    exit;
  end;
  { Şifre komut satırında görünmesin: ortam değişkeniyle alt sürece geçer. }
  SetEnvironmentVariable('KILITX_OTOMATIK_GIRIS_SIFRE', AutoLoginPage.Values[1]);
  try
    if not Exec(ExpandConstant('{app}\kilitx-servis.exe'), 'otomatik-giris-kur "' + User + '"', '',
                SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    begin
      Log(Format('Otomatik giriş ayarlanamadı (çıkış kodu %d).', [Code]));
      if not WizardSilent then
        MsgBox('Otomatik giriş ayarlanamadı: "' + User + '" hesabının şifresi yanlış ya da hesap bulunamadı.' + #13#10 +
               'KilitX kuruldu; Windows açılışta şifre sormaya devam eder. Kurulumu yeniden çalıştırarak doğru şifreyle tekrar deneyebilirsiniz.',
               mbError, MB_OK);
    end;
  finally
    SetEnvironmentVariable('KILITX_OTOMATIK_GIRIS_SIFRE', '');
  end;
end;

function PanelBaslat: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:PANELIBASLAT|0}') = '1');
end;

function JsonEscape(const S: String): String;
begin
  Result := S;
  StringChangeEx(Result, '\', '\\', True);
  StringChangeEx(Result, '"', '\"', True);
end;

procedure ServisGorevi(const Islem: String);
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\schtasks.exe'), '/Change /TN "KilitX\Servis" ' + Islem, '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

{ Kurulum yarıda kaldıysa kapatılan görev yeniden açılır; servis bir dakika içinde kendiliğinden başlar. }
procedure DeinitializeSetup;
begin
  if GorevDurdu then
    ServisGorevi('/ENABLE');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  { Görev, kapanan servisi dakikada bir yeniden başlatır: dosyalar değişirken durur ("servis-kur" yeniden açar). }
  GorevDurdu := True;
  ServisGorevi('/DISABLE');
  { Güncelleme sırasında çalışan programlar dosyaları kilitlemesin. }
  { Servis istemciden önce kapanır: arka plandaki oturumlarda istemciyi o başlatır. Servis, uzaktan güncellemede bu kurulumu başlatan süreçtir; kurulum ondan bağımsız sürer. }
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im kilitx-servis.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im lab-kilit-servis.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im kilitx-istemci.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  { 1.24 ve öncesindeki adı }
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im lab-istemci.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im kilitx-yonetim.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  { 1.29 ve öncesindeki adı }
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im lab-yonetim.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;

procedure WriteSettings;
var
  Lines: TArrayOfString;
begin
    { Sessiz güncelleme (ör. panelden "İndir ve Kur") sunucu/grup vermezse mevcut istemci
      ayarları korunur; aksi halde boş değerlerle üzerine yazılırdı. }
    if WizardSilent and (ExpandConstant('{param:SUNUCU|}') = '') and (ExpandConstant('{param:GRUP|}') = '')
       and FileExists(ExpandConstant('{app}\kurulum.json')) then
      exit;
    { Makine geneli istemci ayarları: yalnızca yöneticinin yazabildiği program klasöründe durur.
      Türkçe karakterler için UTF-8 yazılır. }
    SetArrayLength(Lines, 4);
    Lines[0] := '{';
    Lines[1] := '  "server": "' + JsonEscape(Trim(ServerPage.Values[0])) + '",';
    Lines[2] := '  "group": "' + JsonEscape(Trim(ServerPage.Values[1])) + '"';
    Lines[3] := '}';
    SaveStringsToUTF8File(ExpandConstant('{app}\kurulum.json'), Lines, False);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    exit;
  RemoveOldDir;
  if not WizardIsComponentSelected('istemci') then
    exit;
  { Ad, ayar dosyasına eklenir: önce dosya yazılır. }
  WriteSettings;
  SaveName;
  ImportKeys;
  if AutoLoginWanted then
    SetupAutoLogin;
end;
