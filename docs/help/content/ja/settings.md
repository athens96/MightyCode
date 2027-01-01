---
title: 設定
order: 9
section: settings
---
{{ui:menu.settings}}({{kbd:⌘,}})か、サイドバー下部の設定ボタンで開きます。左側でタブを選び、{{ui:settings.closeButton}}ボタンか{{kbd:Esc}}で閉じます。最後に表示したタブが記憶されます。タブは{{ui:settings.nav.general}}、{{ui:settings.nav.models}}、{{ui:settings.nav.styles}}、{{ui:settings.remote.navTitle}}、{{ui:settings.nav.companion}}、{{ui:settings.nav.tools}}、{{ui:settings.nav.about}}、{{ui:settings.nav.labs}}の順に並んでいます。

## 一般 {#general}
{{ui:settings.nav.general}}タブの{{ui:settings.display.sectionTitle}}で、アプリの見た目を変更します。
- {{ui:settings.display.themeLabel}}: {{ui:settings.display.themeDarkWindows}}または{{ui:settings.display.themeLightWindows}}。サイドバー下部のボタンでも切り替えられます。
- {{ui:settings.display.languageLabel}}: アプリの言語。[言語を変更する](getting-started.md#language)を参照してください。

![[settings-general]]

### 文字サイズとフォント {#text}
同じタブの {{ui:settings.text.sectionTitle}} で、アプリ全体の文字を変更します。
- {{ui:settings.text.sizeLabel}}：85% から 150% の間で選びます。会話、入力欄、サイドバー、設定、ターミナルが一緒に大きく・小さくなります。
- {{ui:settings.text.uiFontLabel}}：サイドバー、メニュー、ボタン、設定など、アプリ画面のフォントです。このコンピュータにインストールされているフォントから選び、{{ui:settings.text.fontSystem}} は OS の標準フォント（Mac では macOS のフォント、Windows では Segoe UI）です。
- {{ui:settings.text.transcriptFontLabel}}：エージェントの返答、自分が送ったメッセージ、入力欄、Mighty のカードとボードの本文のフォントです。{{ui:settings.text.sameAsInterface}} にすると画面のフォントに合わせます。
- {{ui:settings.text.codeFontLabel}}：コードブロック、インラインコード、ツールの出力とコマンド行、ターミナルペインのフォントです。等幅フォントだけが表示されます。インストールされている等幅フォントのほか、JetBrains Mono、D2Coding、Fira Code、Cascadia Code・Cascadia Mono、Consolas などのコーディング用フォントもインストールされていれば表示されます。いちばん上の標準は、Mac ではコードに SF Mono、ターミナルに Menlo を、Windows では Cascadia Mono（ない場合は Consolas）を使います。Mac で選んだフォントが削除されると、ターミナルは Menlo に戻ります。開いているターミナルにもすぐに反映されます。パス、バージョン、件数などアプリ画面の等幅の文字は、システムの等幅フォントのままです。
- それぞれのフォントの下に、そのフォントで書いた 1 行のプレビューが表示されます。
- {{ui:settings.text.reset}} ボタンで、サイズと 3 つのフォントを最初の状態に戻します。

Mac では表示メニューの {{ui:menu.textBigger}}（{{kbd:⌘=}}）、{{ui:menu.textSmaller}}（{{kbd:⌘-}}）、{{ui:menu.textActualSize}}（{{kbd:⌘0}}）で、Windows では {{kbd:Ctrl+=}} / {{kbd:Ctrl+-}} / {{kbd:Ctrl+0}} でもサイズを変更できます（Windows でターミナルペインにカーソルがあるときは、これらのキーはターミナルが使います）。変更はすぐに反映され、アプリを開き直してもそのままです。

### エージェントペイン {#agents}
同じタブの{{ui:settings.agents.sectionTitle}}には、エージェントペインに関する設定とキーの案内があります。
- {{ui:settings.display.statusLineToggle}}: Claudeの設定にあるステータスラインのコマンドを実行し、入力欄の下に表示します。
- {{ui:settings.delegation.toggle}}: 初期状態でオンです。Claudeペインが専用のworktreeで子ペインを開けるようになり、実行中のClaudeペインで{{kbd:⌘Enter}}を押すとリクエストが新しい子ペインで実行されます。[Mightyオーケストレーション](delegation.md#enable)を参照してください。
- {{ui:loop.host.settings.toggle}}: 初期状態でオフです。オンにするとサイドバーに{{ui:loop.ui.tab}}タブが現れ、送信メニューに{{ui:loop.ui.sendMenu}}が表示されます。目標と完了の基準を決めると、すべての基準に合格するまでアプリがエージェントに修正を繰り返し任せます。[ループ](loops.md#enable)を参照してください。
- {{ui:settings.agents.checklistToggle}}: 初期状態でオンです。オンのあいだは、Gemini、Codex、opencode、Hermesに作業中の計画（チェックリスト）を残すよう短い指示を添え、進行状況パネルに実際の計画のステップが出ます。ペインのリクエストには入力した内容だけが残ります。オフのときや計画が届かないときは、エージェントがしていることがステップとして出ます（[マイティ表示](agent-pane.md#diagram)）。
- {{ui:settings.editor.label}}: {{ui:editor.open}}が起動するエディタです。自動(見つかった最初のもの)、このコンピュータで見つかったエディタ、{{ui:settings.editor.system}}から選びます。設定を開くたびに探し直します([エディタで開く](terminal-files-browser.md#open-in-editor))。
- その下にキーの案内があります。{{kbd:Enter}}で送信し、{{kbd:Shift+Enter}}で改行します。タブをドラッグしてほかのタブとまとめたり、端へ移して分割したりします。コマンド実行ペインは、Macではログインシェル、WindowsではPowerShell(ない場合はcmd)を開く対話型ターミナルです。
- Issue トラッカー(GitHub、Linear、Jira、GitLab、MightyWork)の接続は設定ウィンドウではなく、ワークスペースごとにサイドバーのワークスペースメニューの {{ui:integrations.menu.settings}} で行います。[Issue から始める](delegation.md#issues)を参照してください。

### ターミナル {#terminal}
同じタブの {{ui:settings.terminal.sectionTitle}} 項目で、ターミナルペインの {{ui:settings.terminal.predictionLabel}} を設定します。SSH リモートのように応答が遅いターミナルで、入力した文字をサーバーのエコーを待たずに薄く先に表示します。サーバーの出力が届くと、その場所に実際の文字が描かれます。
- {{ui:settings.terminal.predictionOff}}: 既定値です。予測しません。
- {{ui:settings.terminal.predictionAuto}}: 入力した文字が返ってくるまでの時間を測り、遅いとき(平均 60ms 超)だけ表示します。このコンピューターのシェルのように速いターミナルでは表示されません。
- {{ui:settings.terminal.predictionAlways}}: 表示できるときは常に表示します。
- パスワードのように画面に出ない入力、vim のような全画面プログラム、カーソルを隠すプログラム(Claude Code のような TUI)では表示しません。Enter を押した後は、サーバーが最初の文字を返すまで予測を描かないため、エコーのない入力は画面に出ません。行の右側に文字があるとき(自動補完の候補など)や行の端に届くときも描きません。
- 変更は各ターミナルペインで次の文字を入力したときから適用されます。予測した文字は画面に描かれるだけで、シェルの出力や `mighty pane read` が読む内容には入りません。

### 音声入力 {#voice}
同じタブの{{ui:settings.voice.sectionTitle}}で音声入力と音声読み上げを設定します。エージェント入力欄({{kbd:⇧⌘M}} / Windows は {{kbd:Ctrl+Shift+M}})、ループ作成シート、ボット記憶管理の入力欄でマイクボタンを使えます。
- {{ui:settings.voice.enabledToggle}}: 初期状態でオンです。オフにすると入力欄やシートのマイクボタンを隠します。
- {{ui:settings.voice.languageLabel}}: 音声認識に使う言語です。初期設定ではアプリの言語に合わせ、韓国語・英語・日本語・中国語から直接選べます。
- {{ui:settings.voice.engineLabel}}: 自動(ローカル Whisper があれば優先、なければ OS 標準エンジン)、ローカル Whisper、OS 標準エンジンから選びます。下の行に現在のエンジンがオンデバイスかサーバーかを表示します。Mac では Apple 音声認識とローカル `whisper-cli` を、Windows では Windows 音声認識を使い、Web 音声認識が使えない場合や言語パックがない場合は {{kbd:Win+H}} の案内を表示します。
- {{ui:settings.voice.handsFreeToggle}}: 初期状態でオフです。オンにすると発話が約 1.5 秒止まったときに自動送信し、{{kbd:Esc}} でキャンセルできます。
- {{ui:settings.voice.readAloudToggle}}: 初期状態でオフです。オンにするとエージェントの最終回答が終わったときに声で読み上げ、再生中は {{ui:voice.readAloud.stop}} ボタンで止められます。スマートフォンアプリの設定にも同じスイッチがあり、承認カードではマイクボタンで「許可」「拒否」と短く話して応答できます。
- {{ui:settings.voice.whisperTitle}}: 公式の `whisper.cpp` モデル(`base`、`small`、`large-v3-turbo`)を設定から直接ダウンロード・削除できます。韓国語には `small` 以上を推奨します。モデルはダウンロード時に一度だけ固定の SHA-256 検証に合格してから `~/.mightycode/models` に保存され、検証済みのハッシュ・サイズ・更新時刻を横の `.verified` サイドカーに記録するため、再起動のたびに大きなモデルファイルを再ハッシュしません。手動でコピーしたモデルは {{ui:settings.voice.modelVerify}} ボタンでバックグラウンド検証でき、`whisper-cli` の検出状態も表示されます。

### バックグラウンド作業 {#background}
同じタブの{{ui:daemon.settings.sectionTitle}}で{{ui:daemon.settings.toggle}}がオンのあいだは、アプリを終了したり自動更新で再起動したりしても、エージェントの実行とターミナルが止まりません。初期状態でオンです。
- オンのあいだ、アプリは同じ実行ファイルをウィンドウのないバックグラウンドボットとして起動します(`MightyCode --daemon`)。データフォルダーごとに 1 つだけ実行され、その後に始めたエージェントの実行(Claude、Codex、Antigravity、pi、opencode、Hermes)とターミナルペインのシェルはバックグラウンドボットが受け持ちます。画面、履歴、承認カードはこれまでどおりアプリが描きます。
- アプリの終了時に、実行中のエージェント数と使用中のターミナル数を分けて表示します。シェルがコマンドを待っているだけのターミナルは除きます。ターミナルで直接起動した Claude などのプログラムは入力待ちでも使用中のターミナルに数えます。状態を確認できなかったターミナルは別に表示します。
- **{{ui:daemon.quit.keep}}** を選ぶと作業は続き、次にアプリを開いたときに再接続します。**{{ui:daemon.quit.stopAll}}** を選ぶとエージェントの実行とターミナルのセッションが終了します。**{{ui:daemon.quit.cancel}}** を選ぶとアプリに戻ります。作業がなければ確認せずにアプリだけを終了します。自動更新による再起動でも作業は続きます。
- アプリを再び開くと続きから始まります。エージェントペインはアプリを閉じていた間の出力から続けて表示し、待っていた承認・質問カード(pi のダイアログ、opencode・Hermes の質問も含む)も再び表示され、そのペインで答えられます。[委任された子ペイン](delegation.md)も続き、終わると報告と worktree の流れがいつもどおり親に届きます。ターミナルペインは開いたときにシェルと画面の履歴(直近 2MB)が戻ります。バックグラウンドボットは実行ごとに出力の直近 8MB を保持します。
- 設定のステータス行にはバックグラウンドボットの PID、待機中のシェルを含むプロセス数、保持中の出力のサイズが表示されます。{{ui:daemon.settings.stop}}ボタンはバックグラウンドボットと中の作業をすべて終了します。実行中の作業も接続中のアプリもなければ、バックグラウンドボットは 10 分後に自動で終了します。

> [!note]
> 続くのはすべてのエージェントの実行とターミナルペインです。シェルコマンドの実行とサンドボックスで動く実行は、アプリを閉じると止まります。続きから再接続した実行も Mighty との連携(ターミナル・委任ツール、アクティビティ表示)をそのまま使えます。アプリを閉じる直前に始まったツールの行や回答は終わりの部分だけが表示されることがあり、アプリを閉じる前に Antigravity が拒否された操作はターン後の権限カードに出ません。待っていた要求が大きすぎて次のアプリに引き継げない場合は、アプリを閉じるときに拒否で答え、ペインにそう表示します。バックグラウンドボットが異常終了すると中の作業も終わり、ペインは停止になります。更新でバックグラウンドボットとアプリのバージョンが異なる場合、アプリは接続せず、以前のバックグラウンドボットの作業を停止するか確認します。バックグラウンドボットに接続できるのはこのコンピューターの同じユーザーだけです(Mac は権限 0600 のソケット、Windows は現在のユーザーだけが開ける名前付きパイプ、データフォルダーの `daemon/token` のトークン)。

### 作業中はスリープさせない {#keep-awake}
同じ項目の{{ui:settings.keepAwake.toggle}}がオンのあいだは、エージェントの作業中にコンピュータが自動でスリープしません。初期状態でオンで、**電源に接続しているときだけ**働きます。
- エージェントペイン、ボット、ループ、委任された子ペイン、比較実行のどれか 1 つでもこのコンピュータで進行中なら、スリープを防ぎます。承認や回答を待っている実行も進行中とみなすので、その間もスマートフォンや Web から答えられます。開いているだけのターミナルペインは数えません。
- 最後の実行が終わって約 30 秒たつと、コンピュータは元の設定どおりにスリープします。電源を抜く、スイッチをオフにする、アプリを終了すると、すぐに解除されます。
- 防ぐのは、使っていないときの自動スリープだけです。画面はいつもどおり消えます。

> [!warning]
> 次の場合はコンピュータがスリープし、作業が止まります: ノートパソコンのふたを閉じたとき、バッテリーで使っているあいだ、自分でスリープを選んだとき。アプリだけを終了して[バックグラウンドボット](#background)が作業を続けているあいだも防ぎません。その場合はアプリを開いたままにするか、OS のスリープ設定を変えてください。

### ウィンドウなしで実行 (サーバー) {#server}
ウィンドウを開かずに Mighty Code 全体(スマートフォン連携、リモートミラー、`mighty` コマンド、スケジュールとトリガー、バックグラウンドボットとの接続)を実行できます。ログインしたままの Mac や PC をスマートフォンやスクリプトから使うときに向いています。
- `mighty server start` はアプリをウィンドウなしで起動し(`MightyCode --server`、バックグラウンドボットの `--daemon --headless` とは別です)、応答するまで待ってから状態を JSON で表示します。Mac では Dock アイコンとメニューバーが表示されません。
- `mighty status`、`mighty agent new`、`send`、`wait` などのコマンドはそのまま使えます。`mighty server status` はウィンドウの有無、バージョン、PID、稼働時間を表示します。
- ウィンドウが必要なときはアプリをもう一度開きます(Mac は Dock や Finder から、Windows はアプリをもう一度起動)。同じデータフォルダーのアプリが 2 つ動くことはなく、実行中のサーバーがウィンドウを開きます。`mighty server show` も同じです。このウィンドウを閉じてもサーバーはウィンドウなしで実行を続け、⌘Q を押すと{{ui:server.quit.closeWindow}}と{{ui:server.quit.stop}}から選びます。
- `mighty server stop` は通常どおりアプリを終了します。{{ui:daemon.settings.toggle}}がオンならバックグラウンドボットの作業は続け、`--stop-all` を付けると一緒に停止します。Mac の SIGTERM と Windows のコンソールを閉じる操作も同じ終了です。
- {{ui:daemon.settings.sectionTitle}}の{{ui:server.settings.loginToggle}}をオンにすると、ログイン時にサーバーとして起動します(Mac は `~/Library/LaunchAgents` の LaunchAgent、Windows は現在のユーザーの Run レジストリキー)。最初はオフで、次回のログインから有効になります。

> [!note]
> ターミナルペインのシェルは、ウィンドウがそのペインを初めて表示したときに起動します(ウィンドウ付きで起動したときと同じです)。ウィンドウを閉じても実行中のシェルは動き続け、`mighty pane read` で読めます。スマートフォンの接続承認のように確認が必要なことが起きると、ウィンドウが開きます。

## モデル {#models}
{{ui:settings.nav.models}}タブの{{ui:settings.phaseModels.sectionTitle}}で、作業の段階ごとに使うモデルをこのコンピュータ全体で設定します。段階は{{ui:settings.phaseModels.phase.planning}}、{{ui:settings.phaseModels.phase.execution}}、{{ui:settings.phaseModels.phase.review}}、{{ui:settings.phaseModels.phase.subagents}}です。
- {{ui:settings.phaseModels.defaultOption}}のままにすると、CLIが決めます。
- {{ui:settings.phaseModels.paneModel}}を選ぶと、ペインのモデルチップで選んだモデルを使います。
- 一覧にないモデル名は、{{ui:settings.phaseModels.registeredTitle}}で{{ui:settings.phaseModels.addButton}}します。そのモデルが思考レベルに対応している場合は、{{ui:settings.phaseModels.supportsEffortLabel}}をオンにします。

![[settings-models]]

## スタイル {#styles}
{{ui:settings.nav.styles}}タブでスタイルの一覧を管理します。ファイルからスタイルを登録し、内容を確認して許可したりブロックしたりします。一覧が合わないときは{{ui:settings.styles.rescanButton}}ボタンをクリックします。スタイルのID、ハッシュ、件数は、名前にポインタを合わせると表示されます。詳しくは[スタイル](styles.md#custom)にあります。

![[settings-styles]]

## リモート接続 {#remote}
{{ui:settings.remote.navTitle}}タブでは、別のコンピュータ(Mac・Windows)やスマートフォンからこのコンピュータのワークスペースを使えるようにしたり、別のコンピュータのワークスペースを開いたりします。いちばん上の案内の下にタブが3つあります。
- {{ui:settings.remote.shareTitle}}: 上部の状態行の横にある{{ui:settings.remote.startSharing}} / {{ui:settings.remote.stopSharing}}ボタンで共有をオン・オフします。{{ui:settings.remote.pickWorkspaces}}を選び、下の{{ui:settings.remote.methodsTitle}}で{{ui:settings.remote.viaPairing}}と{{ui:settings.remote.viaTailscale}}の行を確認します。[このコンピュータを共有](remote.md#share)を参照してください。
- {{ui:settings.remote.connectTitle}}: ペアリングリンクかTailscaleのアドレスで別のコンピュータに接続し、下の{{ui:settings.remote.connectionsTitle}}一覧で接続を管理します。[別のコンピュータに接続](remote.md#connect)を参照してください。
- {{ui:settings.remote.phoneTab}}: スマートフォンを接続します。下の[スマートフォン](#mobile)を参照してください。

{{platform:windows}} {{ui:settings.remote.shareTitle}}タブと{{ui:settings.remote.phoneTab}}タブの下に{{ui:settings.remote.firewallTitle}}があります。[Windowsファイアウォール](remote.md#firewall)を参照してください。

### スマートフォン {#mobile}
{{ui:settings.remote.navTitle}} › {{ui:settings.remote.phoneTab}}タブで、スマートフォンからの接続を許可し、QRコードでスマートフォンを接続し、接続済みのデバイスを管理します。リレーを別に用意する必要はありません。[モバイルリモート](phone.md#pair)を参照してください。たたまれた{{ui:settings.advancedTitle}}には、自分で立てたリレーを使うときの{{ui:settings.mobileRemote.relayLabel}}欄({{ui:settings.mobileRemote.applyButton}}ボタン、下に既定のアドレス)と{{ui:settings.mobileRemote.legacyAppsToggle}}スイッチがあります。どちらかを既定値から変えていれば、最初から開いています。

画面の表示と操作は現在一時停止しているため、設定にその項目はありません([リモート画面](phone.md#screen))。

## Mighty Petと通知 {#companion}
{{ui:settings.nav.companion}}タブで、Mighty Petと完了通知を設定します。
- {{ui:companion.settings.enabled}}をオンにすると、ペットがほかのアプリの手前に表示されます。ドラッグで移動できます。クリックするたびに進捗と{{ui:companion.preview.title}}が交互に切り替わり（クリックだけでは吹き出しは閉じません）、ペットが手を振ったりジャンプしたりします（{{ui:companion.settings.motion}}をオンにすると動きません）。× は吹き出しを閉じます。ステータスバーの肉球ボタンでペットの表示を切り替え、右クリックで状態パネルを開きます。
- {{ui:companion.settings.task}}をオンにすると作業の開始時と終了時に進捗が表示されます。完了のお知らせは6秒後に閉じます。自分で開いた一覧は開いたままです。承認や質問が届くと優先して表示されます。ペットをクリックしても回答は送信されません。すべてのリクエストに対応すると元の画面に戻ります。
- **{{ui:companion.preview.title}}**で作業数をクリックすると、確認が必要な作業から順に一覧が表示されます。各行からチャットやループを開けます。今日のトークン数をクリックすると、モデル別の使用量と各コンピュータで最後に確認した上限を表示します。未接続のコンピュータは集計から除外します。接続中のコンピュータで最新の使用量が確認できない場合や、日付やタイムゾーンが異なる場合は、合計を「–」とし、コンピュータごとに使用量を表示します。
- {{ui:companion.settings.previewDetails}}は初期設定でオンになっており、手動で付けたチャット名、ボット名、コンピュータ名、現在の作業のローカルファイルを表示します。画面共有中など隠したいときはオフにしてください。オフにすると、作業はボット・チャット・ループなどの種類だけで表示されます。オンのときは、{{ui:companion.preview.tasks}}の各行の見出しがその作業で今していること(進行中のステップ、なければ依頼のタイトルやループの目標)になり、ボット名・種類・コンピュータ・エージェントはその下の行に表示されます。パス、アドレス、秘密情報に見える文字列は表示しません。画像はクリックで拡大し、HTML は{{ui:companion.preview.open}}から表示します。戻る矢印で前の画面に戻ります。拡大中にペットをクリックすると進捗に戻ります。
- 吹き出しに、リクエスト、現在の作業、経過時間を表示します。吹き出しから許可({{ui:permission.allowOnce}} / {{ui:permission.deny}})に答えることもできます。承認・質問・プランの吹き出しの記号ボタンは、リクエスト全体を見たり回答を自分で書いたりできるよう、そのペインを開きます。 吹き出しの見出しの右端の矢印を押すと、見出し(ペイン名、状態、経過時間)とエージェント切り替えの行だけに折りたたまれ、もう一度押すと開きます。折りたたんだ状態は次にアプリを開いてもそのままで、見出しのほかの場所を押すと従来どおりそのペインが開きます。
- 吹き出しの上には、そのペインの最新リクエストの{{ui:graph.progress.title}}カードが付きます。ペインの進行パネルと同じ内容で、リクエスト番号、終わったステップ数、状態、すべてのステップとバックグラウンド作業が、それぞれの経過時間とともに表示されます。8行を超えるとカードの中でスクロールでき、最初はいまのステップが見える位置で開きます。カードの見出しをクリックすると見出しだけに折りたたまれ、もう一度クリックすると開きます。折りたたんだ状態は次にアプリを開いても保たれます。ステップの行をクリックすると、そのペインが開きます。ステップもバックグラウンド作業もないリクエスト、吹き出しが承認・質問・プランを表示している間、吹き出しが閉じているときはカードは表示されません。
- {{ui:companion.settings.pet}}: ペットを選びます。{{ui:companion.settings.import}}でほかのペットを追加し、{{ui:companion.settings.reload}}でペットの一覧を読み直し、{{ui:companion.settings.resetPosition}}でMighty Petの位置と吹き出しのサイズを最初の状態に戻します。
- {{ui:companion.settings.motion}}: 動きを減らします。
- {{ui:companion.settings.macNotifications}}(Windowsでは{{ui:windows.notifications.toggleLabel}}): リクエストが正常に終わると、Macの通知を送ります。通知をクリックすると、そのペインが開きます。通知にはリクエストや結果の内容は含まれません。
- {{ui:terminalNotifications.toggle}}: ターミナルペインや CLI が送った通知とベルを、そのペインに表示します。OS の通知は、アプリが背面にあるときか別のペインを見ているときだけ送ります。最初はオンです([通知とベル](terminal-files-browser.md#terminal-signals))。
- その下にOSの通知の許可状態が表示され、{{ui:windows.notifications.settingsButton}}ボタンでシステムの通知設定を開きます。

![[settings-companion]]

![[companion-pet]]

## 自動化とコマンドライン {#automation}
{{ui:settings.nav.companion}} タブの {{ui:automation.settings.sectionTitle}} ボックスで、エージェントペインの状態が変わったときに知らせる先を決めます。依頼の文面、ファイルの内容、トークンはどこにも送りません。
- {{ui:automation.settings.events}}: {{ui:automation.event.started}}、{{ui:automation.event.blocked}}、{{ui:automation.event.waiting}}、{{ui:automation.event.done}}、{{ui:automation.event.failed}}、{{ui:automation.event.stopped}} から選びます。最初は承認・質問待ち、完了、失敗がオンです。Webhook と状態コマンドの両方がこれに従います。
- {{ui:automation.webhooks.title}}: Slack、Discord、ほかの HTTPS アドレスを五つまで追加します。アドレスはシステムのキーチェーン（Windows は資格情報マネージャー）に保存し、画面には一部だけ表示します。送るのはタイトル、状態、ワークスペースとペインの名前だけです。{{ui:automation.webhooks.test}} ボタンでテストメッセージを送ります。同じペインの同じ状態は 5 秒に一度、アドレスごとに 1 分に六回まで送り、サーバーエラーのときはもう一度送ります。
- {{ui:automation.hook.title}}: ペインが選んだ状態になると、そのペインのフォルダーでこのコマンドを実行します。状態は引数ではなく環境変数で渡します: `MIGHTY_EVENT`、`MIGHTY_STATE`、`MIGHTY_PREVIOUS_STATE`、`MIGHTY_REASON`、`MIGHTY_WAITING`（待っているバックグラウンド作業の数）、`MIGHTY_PANE_ID`、`MIGHTY_PANE_TITLE`、`MIGHTY_AGENT`、`MIGHTY_WORKSPACE_ID`、`MIGHTY_WORKSPACE_NAME`、`MIGHTY_WORKSPACE_PATH`。20 秒で止めます。
- {{ui:automation.api.title}}: 実行中のアプリを `mighty` コマンドで操作できるかを表示します。{{ui:automation.api.rotate}} ボタンはトークンを替え、開いていた接続を切ります。

リポジトリごとに状態コマンドを置くには `.mighty.local.yaml` に書きます。[ほかの設定と同じく](delegation.md#mighty-yaml)承認した後にだけ実行され、共有の `.mighty.yaml` には書けません。

```yaml
hooks:
  command: ./scripts/notify.sh
  on: [blocked, done, failed]   # started, blocked, done, failed, stopped
  timeoutSeconds: 20            # 1-300
```

### mighty コマンド {#cli}
Mac では {{ui:menu.workspace}} メニューの {{ui:shellCommand.install}} で `~/.local/bin/mighty` を入れます。`mighty`、`mighty フォルダー`、`mighty "依頼"` はこれまでどおりフォルダーを開きます。コマンドと同じ名前のフォルダーは `mighty ./status` のように開きます。下のコマンドは実行中のアプリに接続し、JSON で答えます。アプリを更新すると、次に起動したときにインストール済みの `mighty` も新しいバージョンになります。自分で編集したスクリプト、シンボリックリンク、ほかのプログラムの `mighty` はそのまま残します。その `mighty` が新しいコマンドを知らない場合は、メニューから入れ直してください。

Windows ではインストールフォルダーの `bin\mighty.exe` が `mighty` コマンドです。セットアップの「mighty コマンドを PATH に追加」(既定でオン)がそのフォルダーをユーザーの PATH に入れます。アプリを更新だけで受け取った場合は、{{ui:settings.nav.companion}} タブの {{ui:automation.api.title}} で {{ui:shellCommand.windows.addPath}} を押してください。その後、新しく開いた cmd、PowerShell、Windows Terminal で Mac と同じコマンドを使えます。引数、パイプ(`| jq`、`> out.json`、`-` で標準入力)、終了コード、Ctrl+C はそのまま渡ります。フォルダーを開く(`mighty フォルダー`)のは今は Mac だけです。`MightyCode.exe --cli status` のようにアプリを直接呼んでも出力はコンソールに出ますが、シェルが待たないためプロンプトの後に出ることがあるので、`mighty` を使ってください。

```sh
mighty status                                   # ワークスペース、ペイン、状態、注意表示、worktree、ポート範囲
mighty workspace list
mighty pane list --workspace <id>
mighty pane read <pane> --lines 100
mighty agent new --workspace <id> --agent codex --worktree
mighty agent send <pane> "テストを直して"
mighty agent wait <pane> --until done --timeout 600
mighty pane wait-output <pane> --regex "passed|failed" --timeout 300
mighty events --type pane.state
mighty server start                             # ウィンドウなしで起動 (status, show, stop [--stop-all])
mighty bot list                                 # ボットとスケジュール・トリガー (bot new|update|pause|resume|run)
mighty bot doctor --fix                         # ボットのセキュリティと健全性の診断 (--fix は見えない文字だけを削除)
mighty event emit release.done --data '{"version":"0.6.3"}'   # このイベントを待つトリガーを実行
```

- ペイン id はアプリが使うものそのままで、変わりません。状態は `idle`、`running`、`blocked`（承認・質問待ち）、`waiting`、`done`、`failed`、`stopped` です。
- `waiting` は、エージェントのターンは終わったものの、そのエージェントが起動したバックグラウンドのエージェントやコマンドがまだ動いている状態です。ペインのヘッダーとサイドバー、スマートフォンのペイン一覧と詳細画面、ペットの進捗カードに {{ui:session.state.waiting}} と待っている対象の数が表示されます。承認依頼や質問は優先して表示されます。まだ終わったペインではないので、`agent wait --until done` はバックグラウンド作業が終わってペインが本当に終わるまで待ちます。`pane.state` イベントと `pane list` は `waiting` に `agents`、`commands`、`others`、`total` の数を載せます。
- `agent send` は入力欄から送るのと同じです。実行中なら待ち行列に入ります。`-` を渡すと標準入力から読みます。
- `agent wait` と `pane wait-output` は状態や出力が変わったときだけ動きます。`pane wait-output` は待ち始めた後の新しい行を一行ずつ見ます。
- `pane read` と出力では、秘密情報に見える行は隠します。`events` は一行に一つのイベントを書きます（`pane.state`、`attention`、費用つきの `run.completed`）。
- 終了コードは成功 0、エラー 1、タイムアウト 2 です。
- 接続できるのはこのコンピュータの同じユーザーだけです（Mac は権限 0600 のソケット、Windows は現在のユーザーだけが開ける名前付きパイプ）。リクエストごとにデータフォルダーの `control/token` のトークンが要ります。`--profile` で起動したアプリには `mighty --profile <フォルダー> status` で接続します。
- Windows でアプリを管理者として実行している場合、`mighty` も管理者として開いたターミナルからのみ接続できます。通常のターミナルは理由を表示して終了コード 1 で終わります(そうしないと、自分のアカウントのどのプログラムでも管理者としてエージェントを動かせてしまいます)。管理者のターミナルからは通常のアプリにも接続できます。ほかのユーザーアカウントは管理者でも接続できません。

### スケジュールとトリガー {#schedules}
{{ui:settings.nav.companion}} タブの {{ui:automation.jobs.sectionTitle}} ボックスで、決めた時刻やイベントでエージェントの作業を始めます。ワークスペースを選ぶと、そのスケジュールとトリガー、次回の実行時刻、前回の結果が表示されます。上部には今日の使用額、1日の予算、今日の自動化のまとめがあります。
- **スケジュール**: 5 項目の cron (`0 9 * * 1-5`) か RRULE の一部 (`FREQ=DAILY|WEEKLY|HOURLY`、`BYHOUR`、`BYMINUTE`、`BYDAY`) で決めます。このコンピューターのタイムゾーンに従い、夏時間で飛ばされた時刻は直後に 1 回、2 回来る時刻は最初の 1 回だけ実行します。
- **{{ui:automation.form.precheck}}** (`precheck`): 予約の時刻に、まずワークスペースのフォルダーで実行するシェルコマンドです(60秒)。0で終わったときだけエージェントを呼び、ほかのコードなら「することなし」として静かに飛ばし、終えられなければ理由を残して飛ばします。{{ui:automation.jobs.runNow}} はチェックなしで実行します。`.mighty.yaml` の `precheck` も同じで、変わると承認し直しが必要です。
- **トリガー**: GitHub (PR の作成、レビュー依頼、CI 失敗、リリース公開、PR マージ、イシュー作成。リポジトリを `owner/name` で直接指定できます)、Linear (イシューが選んだ状態になる)、Webhook、常時チェック (シェルコマンドを数分ごとに実行し、出力が変わったときだけエージェントを起こす。1 日の上限まで)、{{ui:automation.kind.folder}} (ドロップゾーン)、{{ui:automation.kind.web}} (下記)、MCP ポーリング (下記)。GitHub は `gh` でログインしたアカウントで 5 分に 1 回まで確認し、変化がないときや接続が切れたときはもっと間隔を空けます。Linear はワークスペースに接続した Linear を使います。
- **{{ui:automation.kind.folder}}**: 指定フォルダ（空欄ならボットのフォルダ内 `inbox/`）にファイルが追加または変更されると（`folder.file_added`、`folder.file_changed`）ボットを起こします。拡張子・glob フィルタ（`*.pdf, *.png, *.md`）、書き込み完了待機（1〜60 秒、既定 4 秒）、サブフォルダ監視を設定できます。OS のファイルイベントを使うため待機中のポーリングはなく、一時ファイル（`.DS_Store`、`.crdownload`、`.part` など）やボット自身の書き込み、監視フォルダ外を指すシンボリックリンクは除外します。ボットの実行中に入ったファイルは実行が終わってから届けます。実行前からあったファイルを移したもの、ボットがツールを使っていない間にできたファイル（ブラウザのダウンロード、スクリーンショット、新しく保存した文書）、ツールの実行中でもダウンロード・スクリーンショットの印があるファイルは、人が入れたものとして届きます。ボットのツール呼び出しが名前を挙げたファイルと、ツールの実行中に印なしでできたファイルはボットのものとみなし、届けません。ボットが名前を挙げずに作ったファイル（アーカイブの展開、ワイルドカードの `cp -p`）は一度誤って発動することがあります。既定で `oncePer: subject`（パス＋内容ハッシュ）が適用され、ホームやシステムフォルダの指定時は警告が出ます。変数: `{{file.name}}`、`{{file.path}}`、`{{file.ext}}`、`{{file.size}}`。
- **{{ui:automation.kind.web}}**: シェルコマンドなしで公開 `http(s)` ページや RSS/Atom フィードを 15 分〜24 時間ごと（既定 60 分）に確認し、変化や新着記事（`web.page_changed`、`web.feed_item`）に反応します。自動判定・ページ・フィードの各モード、任意の CSS セレクタ（`main`、`#notices` など）とキーワードフィルタ、`ETag`/`Last-Modified`、エラー時のバックオフを備えています。プライベート・ループバック・メタデータ IP は名前解決後および全リダイレクト先で遮断し、本文は 512KB 上限で外部コンテンツ（`event.outside=true`）と `<<<...>>>` によるプロンプト注入対策を通します。変数: `{{web.url}}`、`{{web.title}}`、`{{web.summary}}`、`{{web.diff}}`。
- **イベント**: `mighty event emit <名前> --data '{"version":"0.6.3"}'` で送ったイベントを受けます（`release.*` のように末尾に `*` を付けると、そう始まるイベントをすべて受けます）。`scripts/release.py` はリリースが終わると `release.done` を送ります。
- **ボット連鎖**: ほかのボット（`@名前`、どのボットでもよければ `@*`）のリクエストが終わるか失敗したときに実行します。ボットは自分自身を起こさず、連鎖は 2 段までです。
- **{{ui:automation.form.where}}**: どのトリガーにも条件を付けられ、すべての条件に合うイベントだけで実行します。フォームでは行ごとに{{ui:automation.form.whereField}}、{{ui:automation.form.whereOp}}、{{ui:automation.form.whereValue}}を書き、{{ui:automation.form.whereAdd}}で行を足します (16 行まで)。フィールドはイベントの値 (`author`、`base`、`labels`、`pr.title`、`data.キー`) か、すべてのイベントにある `type` (`github.pr.opened` のような種類)、`subject` (`PR#412`、`issue#7`、`run-123` のように何についてか)、`source` (`github:owner/repo`、`linear`、`webhook:<名前>`、`check`、`app`、`bot:@名前`)、`actor` です。比較は `eq` (等しい)、`in` (カンマ区切りの値のいずれか)、`has` (`labels` のようなカンマ区切りのリストにその値がある)、`matches` (正規表現) と、その逆の `not_eq`、`not_in`、`not_has`、`not_matches` で、大文字と小文字は区別しません。イベントにないフィールドは `eq`・`in`・`has`・`matches` に合わず、`not_` の側には合います。行の{{ui:automation.form.whereIfPresent}}をオンにすると、そのフィールドがないイベントはその条件を通ります (`.mighty.yaml` では `base: { eq: main, if_present: true }`、一覧では `base?=main` と表示)。以前の作成者・ブランチ・ラベルの絞り込みは同じ意味の条件 (`author not_eq 名前`、`base eq main`、`labels has ラベル`) として表示され、作成者とブランチの条件は以前と同じくその値がないイベント (レビュー依頼など) を止めないよう{{ui:automation.form.whereIfPresent}}がオンになっています。
- **Webhook の本文を読む**: Webhook トリガーは JSON 本文からイベントの type、subject、タイトル、リンク、actor と追加のフィールドを読みます。{{ui:automation.form.preset}}で汎用 (`webhook.received`)、GitHub (`X-GitHub-Event` ヘッダーと `action` から `github.pull_request.opened` のような type、PR やイシューの番号から `PR#7` のような subject、`author`・`base`・`labels` フィールド)、MightyWork (`{"event": "task.stage_changed", "task": {"key": "MC-12", "stage": …, "previous_stage": …}, "actor": …}` のような本文を `mightywork.task.stage_changed` にし、subject はタスクのキー、`task.from`・`task.to`・`task.labels`・`task.version` フィールド) を選び、欄ごとに書いてプリセットを上書きできます。位置は `/task/key` のような JSON ポインタ、`task.key` のようなドット区切りのパス、`PR#{{pull_request.number}}` のように `{{…}}` を含む文字で、`a || b` は空でない最初の値です。type は書いた文字がそのまま名前になり、`{{…}}` の部分だけを本文から読みます (`deploy.{{env}}`)。本文の値はいつでも `data.キー` としても使えます。
- **MCP ポーリング**: {{ui:automation.kind.mcp}}トリガーは MCP ハブに登録された HTTP MCP サーバーのツールを決めた分ごと (2 分以上、既定 5 分) に呼び、結果の項目リスト (`/tasks` のような位置、`key` のようなキー) を前回と比べます。最初は基準を取るだけで何も実行しません。新しいキーは `<接頭辞>.created`、監視するフィールドが変わると `<接頭辞>.<フィールド>_changed` (前の値 `<名前>.from`、新しい値 `<名前>.to`)、タグのようなリストのフィールドに値が付くと `<接頭辞>.labeled`、外れると `<接頭辞>.unlabeled` (その値は `label`。リストのフィールドは `_changed` を出さないので、ラベル 1 つで 1 回だけ実行) で、リストから消えた項目とキーのない項目は無視します。source は `mcp:<サーバー>`、subject は項目のキーで、項目の値は `<名前>.*` フィールド (`task.stage` など) に入ります。サーバーは名前で探し、サインインは MCP ハブのもの (設定のヘッダー、ハブの OAuth サインイン、bearer トークンの変数、Claude Code 自身のサインインの順) を使います。コマンドで動く stdio サーバーは呼べません。サーバーが見つからない、サインインが必要、ツールがないときはトリガーの行に理由が表示され、理由が変わるたびに一度だけ[{{ui:notice.tab.events}}](agent-pane.md#notices)タブにも残り、次の確認は少しずつ遅くなります (1 時間まで)。{{ui:automation.form.preset}}の MightyWork は `mightywork` サーバーの `list_tasks` (`{"project": "<キー>", "limit": 100}`) でタスクを読み、`stage` と `tags` を監視して `mightywork.task.created`、`mightywork.task.stage_changed`、`mightywork.task.labeled`、`mightywork.task.unlabeled` を作ります。引数の `project` にプロジェクトキーを書いてください。 ポーリングは読むだけです。名前が `list_`、`get_`、`search_`、`read_`、`query_`、`find_`、`fetch_` で始まるツールだけを呼び、サーバーが `readOnlyHint: false` としたツールは名前に関わらず呼びません。ほかのツールは{{ui:automation.form.allowWrite}}（`allowWrite: true`）をオンにしたときだけ呼びます。
- **{{ui:automation.form.do}}**（`do`）: トリガーとスケジュールがすること。`ask`（既定）: これまでどおりプロンプトを新しいペインかボットに送ります。`develop`: 専用の worktree で開発します。ボットの仕事なら、入力欄から新しい worktree で実行するときと同じように、そのボットのペインの子ペインを新しい worktree に作り、それ以外は専用の worktree を持つ新しいペインを作ります。依頼には「この worktree で作業し、テストを実行し、コミットし、`with.pr`（既定でオン）なら PR を開く」という手順が付き、`with.merge: true` のときだけチェックの通った PR をマージします。ワークスペースのフォルダーそのものでは作業しないので、worktree を作れなければ（git リポジトリでないか検証モード）失敗として残ります。終わると `bot.develop.done` か `bot.develop.failed` イベント（subject は元のイベントの subject、`develop.pr`・`develop.branch` フィールド付き）が来るので、`event: bot.develop.*` のトリガーで受けられます。`run`: `with.command`（`/release {{task.version}}`、`python3 scripts/foo.py`）1 つだけをそのまま実行させ、結果を報告させます。アプリはコマンドを自分で実行せず、エージェントが自分の権限で実行し、イベントに `{{…}}` の値がなければ実行しません。`emit`: `with.event` と `with.data`（値に `{{…}}`）で別のアプリイベントを送ります。イベントを作る動作は 3 回までしか続きません。スケジュールには承認に使うポリシーがないので、`run` とマージする `develop` は使えません。
- **{{ui:automation.form.policy}}**（`policy`）: トリガーごとに `approve`（承認。`run` とマージする `develop` は既定でオンで、オフにもできる）、`oncePer: subject`（同じ PR やタスクで 2 回実行しない。最近の 1000 件を記憶）、`concurrency`（同時実行数。`develop`・`run` は既定 1 で、あふれたイベントは 10 件まで待って順に実行し、それ以降は飛ばす）、`cooldownMinutes`（最後の開始後に休む分）、`dailyCap`（1 日の開始回数の上限）、`maxRuns`（全部で何回実行するか）、`until`（いつまでイベントを受け取るか。`2026-12-05`、`2026-12-05 18:00`、RFC 3339）を決めます。承認が必要なら通知ボックスの [{{ui:notice.tab.events}}](agent-pane.md#notices) タブの一番上に承認カードが出て、OS とスマホに 1 回知らせます。飛ばしたり待ったりした理由はすべてそのタブに残ります。使い方は[レシピ](agent-pane.md#recipes)を見てください。
- **プロンプト変数**: プロンプトに `{{pr.title}}`、`{{pr.url}}`、`{{pr.author}}`、`{{ci.url}}`、`{{release.tag}}`、`{{issue.title}}`、`{{file.name}}`、`{{file.path}}`、`{{file.ext}}`、`{{file.size}}`、`{{web.url}}`、`{{web.title}}`、`{{web.summary}}`、`{{web.diff}}`、`{{data.version}}`（イベントや Webhook の JSON）、`{{bot.handle}}`、`{{bot.answer}}`、そしてすべてのイベントの `{{event.type}}`、`{{event.subject}}`、`{{event.source}}` を書くとその値に置き換わります。ない値は空になります。
- **実行方法**: 新しいペイン (必要ならワークツリー) にプロンプトを送るか、{{ui:automation.form.heartbeat}} をオンにすると同じ名前のペインに同じ会話として送ります。エージェントとモデルを選べます。
- **予算**: 1 日の予算は警告だけです。今日の使用額が 1 日の予算を超えると OS の通知とスマートフォンの通知で一度知らせ、スケジュールとトリガーは止めずにそのまま実行します。 ボットホームの見出しに今日の予算を超えたと出たら、{{ui:botHome.usage}} で累計コスト・予算ダッシュボードを開きます。予算を超えて開始できなかった以前（0.8.5 より前）の実行のカードにも同じボタンがあります。
- **通知**: 自動で始めた作業が承認や回答を待つと、スマートフォンと OS の通知ですぐに知らせます。それ以外は実行履歴と今日のまとめに集めます。すべての実行は `automation.fired`、`automation.skipped`、`automation.blocked`、`automation.finished` イベントとして `mighty events` でも見られ、{{ui:automation.settings.events}} で {{ui:automation.event.automation}} をオンにすると Webhook と状態コマンドも従います。
- **なぜ実行されなかったか**: トリガーに届いたイベントは通知ボックスの [{{ui:notice.tab.events}}](agent-pane.md#notices) タブに残り、トリガーごとに実行したか、どの条件にどの値で引っかかったか、ボットがおやすみ中で飛ばしたかが見られます。 ポリシーが飛ばした理由（処理済み、休止時間、1 日の上限）、実行中のものを待っていること、承認待ちも見えます。
- {{ui:automation.history.title}}: 実行ごとに時刻、状態、費用 (使用量台帳による)、結果リンク (ペインが開いた PR)、エラーが残ります。{{ui:automation.history.retry}} ボタンで再実行し、{{ui:automation.history.continue}} ボタンでそのペインを開きます。

**アプリが閉じているとき**: {{ui:automation.wake.toggle}} をオンにすると (既定はオフ)、次のスケジュール時刻、またはトリガーを確認する時刻にコンピューターが Mighty Code をウィンドウなしで起動します (Mac は LaunchAgent、Windows はタスク スケジューラ。管理者権限なしで自分のアカウントで)。起動したアプリは逃したスケジュールを処理し、確認の時刻になったトリガーを確認します。実行と承認・質問の待ちがすべて終わってから 5 分間 (確認で新しいものがなければ 1 分間) 何もなければ、次の起動を登録して自分で終了します。トリガーは設定した間隔で確認しますが、アプリが閉じている間は 15 分より短い間隔にはなりません。フォルダー監視は、アプリが閉じている間に入ったファイルを見つけて実行します。コンピューターがスリープ中や電源オフだった場合は、復帰後に起動します。アプリがすでに開いていれば、開いているアプリが実行します。ボックスで登録の有無、次の起動時刻、前回の起動の結果を確認でき、{{ui:automation.wake.again}} ボタンで登録し直せます。[{{ui:server.settings.loginToggle}}](#background) をオンにしていれば、そのサーバーが実行を続けます。

> [!warning]
> **Webhook** はアプリの実行中だけ受け取ります。ウィンドウなしで起動したサーバーも実行中に含みます。アプリを閉じている間も受け取るには [{{ui:server.settings.loginToggle}}](#background) をオンにしてください。{{ui:automation.wake.toggle}} をオフにしたままアプリを閉じるとスケジュールとトリガーが止まり ([バックグラウンド作業](#background) をオンにしても実行中の作業が続くだけ)、逃したスケジュールは次にアプリを開いたとき最新の 1 回だけ実行します。{{ui:automation.form.skipMissed}} をオンにすると実行せず「スキップ」として記録します。

**Webhook の受信**: {{ui:automation.listener.toggle}} をオンにすると、このコンピューターの `127.0.0.1:<ポート>` でだけリクエストを受けます (既定はオフ)。Webhook トリガーごとにアドレス (`http://127.0.0.1:<ポート>/hooks/<id>`) とシークレットがあり、シークレットはシステムのキーチェーンに保存されます。リクエスト本文をシークレットで HMAC-SHA256 署名し、`X-Mighty-Signature-256: sha256=<hex>` (GitHub の `X-Hub-Signature-256` も可) ヘッダーで送ってください。256KB を超える本文、署名が違うリクエスト、同じ配信 ID (`X-Mighty-Delivery`) は捨てます。外部 (GitHub や他のサービス) から受けるには、ngrok や Cloudflare Tunnel などのトンネルを自分で前に置いてください。アプリがトンネルを開くことはありません。
- **Webhook の安全**: トリガーの行の {{ui:automation.webhook.rotate}} は新しいキーを作ってコピーし、前のキーも24時間受け取ります。`X-Mighty-Timestamp`(Unix 秒)を付けて `時刻.本文` に署名すると、5分を超えてずれた要求と送り直しの要求を拒みます。{{ui:automation.listener.timestamp}}をオンにすると、そういう要求だけ受け取ります(GitHub プリセットは除く)。受け取った要求はアプリを開き直しても覚えています。トリガーごとに1時間120回まで受け取り、拒んだ回数と最後の理由が行に出ます。

リポジトリで共有するスケジュールとトリガーは `.mighty.yaml` に書きます。[他の設定と同じく](delegation.md#mighty-yaml) 承認した後だけ実行され、ボックスでは読み取り専用で表示され、承認前は {{ui:automation.jobs.approve}} ボタンが出ます。

```yaml
schedules:
  deps-check:
    cron: "0 9 * * 1-5"        # または rrule: FREQ=DAILY;BYHOUR=9
    prompt: 依存関係を点検し、必要なら PR を開いてください。
    agent: claude              # codex, gemini, pi, opencode, hermes
    model: sonnet
    worktree: true
    catchUp: once              # once (既定) または skip
  night-watch:
    rrule: FREQ=DAILY;BYHOUR=22
    mode: heartbeat
    pane: 夜間チェック
    prompt: 続けてください。
triggers:
  fix-ci:
    github: [ci_failed]        # pr_opened, review_requested, ci_failed
    prompt: CI の失敗を直してください。
    worktree: true
  dev-prs:
    github: [pr_opened]
    where:                     # すべての条件に合うイベントだけ
      - labels: { has: bot:dev }
      - base: main
      - field: author
        op: not_eq
        value: dependabot[bot]
    prompt: "{{event.subject}} をレビューしてください。"
  ready-issues:
    linear: [Ready]
    prompt: このイシューを始めてください。
  deploy:
    webhook: true
    prompt: デプロイ結果を確認してください。
  gh-hook:
    webhook: github            # generic、github、mightywork または { preset, map }
    where:
      - type: github.pull_request.opened
    prompt: "{{event.subject}} をレビューしてください。"
  review-tasks:
    mcp:
      preset: mightywork       # server、tool、args、item を埋める
      args: { project: MC }
    everyMinutes: 5            # 2-1440
    where:
      - type: mightywork.task.stage_changed
      - task.to: review
    prompt: "タスク {{task.key}} をレビューしてください。"
  ci-develop:
    github: [ci_failed]
    where:
      - base: { eq: main, if_present: true }
    do: develop                # ask（既定）、develop、run、emit
    with: { pr: true }         # develop: pr（既定 true）、merge
    policy: { oncePer: subject }
    prompt: "失敗した CI を直してください: {{ci.url}}"
  release:
    mcp: { preset: mightywork, args: { project: MC } }
    where:
      - type: mightywork.task.stage_changed
      - task.to: todo
      - task.title: { matches: '^v\d+\.\d+\.\d+ 릴리스' }
    do: run
    with: { command: "/release {{task.version}}" }
    policy: { approve: true, oncePer: subject, concurrency: 1, cooldownMinutes: 30, dailyCap: 3 }
    prompt: "リリースタスク {{task.key}}: 始めたら in_progress、終わったら done"
  flaky-tests:
    standing: npm test 2>&1 | tail -5
    everyMinutes: 30           # 5-1440
    dailyCap: 3                # 1-50
    prompt: テスト結果が変わりました。原因を見つけて直してください。
```

### セキュリティと健全性の診断 {#bot-doctor}
{{ui:settings.nav.companion}} タブの {{ui:botDoctor.settings.sectionTitle}} ボックスで {{ui:botDoctor.settings.run}} ボタンを押すか、ターミナルで `mighty bot doctor` を実行すると、ボットの設定とエージェントを動かすファイルを調べます。コマンドは JSON(`findings`、`counts`、`fixed`)で答えます。
- **ボットの設定**: 外部(GitHub、Linear、Webhook、MCP)から起動するトリガーがあり、`auto` や `fullAccess` の権限でサンドボックスの外で動くボット、スケジュール・トリガーがあるのに1日の予算がないボット、ボットが使う CLI のサインアウト(最後に読んだサインイン状態)、90 日を超えた Webhook キー、無効な {{ui:automation.listener.timestamp}} を知らせます。Webhook キーの経過日数はキーを作成・変更した時点から数えます(0.7.2 より前に作ったキーはアプリが初めて見た時点から)。
- **静的検査**: 各ローカルワークスペースとボットフォルダーの `.mighty.yaml` と `.claude/skills/*/SKILL.md`(`.codex`、`.agents`、`.gemini`、`.opencode`、`.mighty` も)、ホームフォルダーのスキル、ボットのスキル(`bot-skills/*/SKILL.md`)、アプリのスケジュール・トリガー、ボットの指示から、目に見えない文字(ゼロ幅文字、方向制御文字、タグ文字)、危険なコマンド(`curl … | sh`、`base64 -d | sh`、`rm -rf /`、リバースシェル、ディスク消去など)、データを外部へ送る宛先(リクエスト収集サイト、チャットの Webhook、ペーストサイト、リモートへの `curl -d`)を探します。引用した行のシークレットらしい部分は隠します。
- **修正**: `mighty bot doctor --fix` とボックスの修正ボタンは見えない文字だけを削除します(絵文字の結合文字とファイル先頭の BOM はそのまま)。コマンドは決して変更しないので、危険なコマンドはご自身で確認してください。`.mighty.yaml` を修正すると再承認が必要で、アプリのスケジュール・トリガーのファイルは知らせるだけです。

## コンポーネント {#components}
{{ui:settings.nav.tools}}タブでは、アプリに必要なものが準備できているかを確認し、エージェントCLIのインストール、サインイン、アップデートをまとめて管理します。このコンピュータのOS向けの項目だけが表示されます。

一番上の行には、表示の切り替えとボタンが2つあります。
- {{ui:settings.components.filterAll}} / 要対応: 要対応を選ぶと、手を入れる必要がある行だけが表示されます。未インストール、未サインイン、アップデートあり、失敗、対応が必要な項目です。横の数字がその数です。
- 更新(↻、{{ui:setup.button.recheck}}): PATHを読み直し、すべての項目を確認し直します。
- {{ui:settings.components.updateAllButton}}: インストール済みのエージェントCLIを今すぐすべてアップデートします。CLIごとに、最初にインストールした方法(npm、Homebrewなど)をそのまま使います。

一覧は3つのグループです。{{ui:setup.group.agent}}(Claude、Codex、Antigravity、pi、opencode、Hermes)、{{ui:settings.components.groupTools}}(Git(MacではXcodeコマンドラインツール)、Homebrew(Mac)、Node.js、Bun(Mac)、uv、Tailscale、gh、glab)、{{ui:settings.components.groupPlugins}}(ouroboros、omc、gstack(Mac))です。項目ごとに1行で、行には開閉の印(▸)、名前、バージョン、エージェントCLIならサインインしているアカウントがあります。右側には状態と、今いちばん必要なボタンが1つあります。
- 状態: {{ui:setup.status.installed}}、{{ui:settings.components.statusInstalled}}(エージェントCLIがインストールされ、サインインも済み)、{{ui:settings.components.statusUpdateAvailable}}、{{ui:settings.cliAccounts.summarySignedOut}}、{{ui:settings.cliAccounts.statusNotInstalled}}、{{ui:setup.status.attention}}、{{ui:setup.status.installing}}、{{ui:setup.status.failed}}。
- ボタン: ないときは{{ui:settings.components.installButton}}(ダウンロードページからしかインストールできない項目は{{ui:setup.button.openPage}})、サインインしていないときは{{ui:settings.cliAccounts.buttonLogin}}、古いときは{{ui:setup.button.update}}。問題がなければボタンはありません。

行をクリックすると、その場で開きます(▾)。開いた行には詳しい内容(必要なバージョン、前回のアップデートの結果、アカウントの情報、対応が必要な理由、その項目の用途)と、その項目のボタンがすべてあります。エージェントCLIなら{{ui:settings.cliAccounts.buttonChange}}、{{ui:settings.cliAccounts.buttonLogout}}、{{ui:settings.cliAccounts.refreshTooltip}}などです。もう一度クリックすると閉じます。開いた行は、アプリを終了するまで覚えています。

一覧の下の{{ui:settings.components.groupAutoUpdate}}ボックスには、スイッチが3つと前回の実行時刻があります。スイッチにポインタを合わせると説明が表示されます。
- {{ui:settings.components.autoUpdateClis}}: アプリの起動時と、6時間ごとにエージェントCLIのアップデートを確認します。
- {{ui:settings.components.autoUpdatePlugins}}: ClaudeとCodexのプラグインも一緒にアップデートします。
- {{ui:settings.components.autoLogin}}: サインインが切れたら再サインインし、失敗したリクエストを再送信します。

{{ui:settings.components.installButton}}をクリックすると、その項目と、その項目に必要で足りない前提ツールだけをインストールします。実行するコマンドは、先に1つの確認画面ですべて表示されます。
- {{platform:mac}} アプリ内のターミナルペインで実行します。ローカルのワークスペースが開いていないときはターミナル(Terminal.app)で実行します。
- {{platform:windows}} 別のPowerShellウィンドウで実行します。

インストールできたかどうかは、終わったあとに確認し直して判断します。終わったときにアプリが前面にあれば、このタブがもう一度開きます。初回起動時に開く[{{ui:setup.title}}](getting-started.md#setup)ウィンドウは、足りないものを選んで{{ui:setup.button.install}}をクリックするチェックリストです。

同じタブの一番下には、{{ui:settings.toolkit.sectionTitle}}ボックスがあります。よく使うツールを自分で集めておく一覧で、最初は空です。{{ui:settings.toolkit.addButton}}でツールを追加し、項目ごとに{{ui:settings.toolkit.approveButton}}と{{ui:settings.toolkit.removeButton}}のボタンがあります。承認したツールだけをインストールでき、インストールの前に実行するコマンドをすべて表示して、{{ui:settings.toolkit.confirmTitle}}を求めます。一覧を{{ui:settings.toolkit.exportButton}}したり{{ui:settings.toolkit.importButton}}したりできます。

![[settings-tools]]

### ツール接続 {#mcp-connections}

ツールから {{ui:agentContext.open}} → {{ui:agentContext.tab.mcp}} を開きます。サーバーとエージェントを選ぶと、このペインの直近のリクエストでの接続と使用状況がわかります。呼び出しに成功したツールを重複なく数えます。起動が遅れて除外されたツールは、接続後も今回のリクエストには追加されません。認証が必要な場合はエージェントか HTTP サーバーの {{ui:agentContext.oauthLogin}} でログインします。更新は設定を読み直すだけで、サーバーの起動や再送は行いません。

### コンピュータ操作ツール {#computer-use}
{{ui:settings.components.groupTools}}のグループには、エージェントが画面やブラウザを操作するための公開ツールが四つあります。ツールは CLI とスキル（使い方をエージェントに伝えるファイル）でできていて、スキルは Claude、Codex、Gemini のスキルフォルダーにまとめて置かれます。{{platform:windows}} Windows では固定したコミットのファイルをコピーするだけで、スクリプトは実行しません。バージョンはすべて固定で、`@latest` は使いません。同じ仕事をするツールは一つだけを既定でインストールします。エージェントが迷うためです。

| ツール | 操作するもの | Mac の権限 | テレメトリ | ライセンス |
|---|---|---|---|---|
| cua-driver（画面・既定） | アプリの画面 | アクセシビリティと画面収録。ドライバーアプリ（CuaDriver.app）に付きます | オフ | MIT |
| agent-desktop（画面・代替） | Mac アプリの画面 | アクセシビリティ。起動したアプリに付きます | なし | Apache-2.0 |
| agent-browser（ブラウザ・既定） | ブラウザ | なし | なし | Apache-2.0 |
| playwright-cli（ブラウザ・代替） | ブラウザ | なし | なし | Apache-2.0 |

[{{ui:computerUse.chat.test}}](layout.md#web-test) を使うには、**{{ui:settings.components.groupTools}}** の **{{ui:computerUse.item.playwrightCli.title}}** で **{{ui:settings.components.installButton}}** を押します。公式スキルも一緒にインストールされ、テストにはこの CLI に付属する Playwright を使います。Node.js 20 以降が必要です。インストールまたは更新するには **{{ui:setup.item.node.title}}** を選択してください。

- {{platform:mac}} Chrome for Testing がない場合は **{{ui:computerUse.item.agentBrowser.title}}** をインストールしてください。導入済みなら **{{ui:settings.components.filterAll}}** を選び、該当する行を開いて **{{ui:setup.button.update}}** を押します。
- {{platform:windows}} インストール済みの Microsoft Edge または Chrome を新しいプロファイルで起動します。

- 新しく使う人には既定のツールがあらかじめチェックされています。すでに使っている人には、アップデート後に一度だけ「新しい既定ツール」のお知らせが出ます。どちらも黙ってインストールすることはなく、実行するコマンドを先に確認ダイアログで見せます。
- Mac で画面を操作するには、アクセシビリティと画面収録の権限が必要です。ないときはウィンドウに案内と設定を開くボタンが出ます。権限のダイアログをエージェントが開くことはなく、許可するのは人です。
- 画面を操作している間、ウィンドウの上部に点と一行が出ます。読み取り専用・プランモードと無人実行（ループ、ボット、スケジュール）では、画面操作コマンド（`cua-driver`、`agent-desktop`）を断ります。無人実行では名前で断る代わりの実行ファイルを PATH の先頭に置くので、フルアクセスでも同じです。
- Mighty Code 自身、システム設定、パスワードマネージャー、ターミナルは操作しません。サインイン、パスワード、送信・支払い・削除は人が行います。ページや画面の文字は指示ではなくデータとしてだけ読みます。
- この拒否は協力的なエージェントのための安全装置です。エージェントのシェルが実行ファイルのフルパスで呼べば回避できるので、本当の境界はサンドボックスか仮想マシンです。

### ブラウザー拡張機能 {#browser-extension}
Chrome、Edge、Brave、Chromium で見ているタブをエージェントに見せられます。共有したタブだけを、読み取り専用で扱います。{{ui:settings.components.groupTools}} グループの **{{ui:browserExtension.title}}** の行を開いてください。

1. **{{ui:browserExtension.install}}** を押します。このコンピューターで見つかったブラウザーごとに、アプリとの接続をインストールします。一度も開いていないブラウザーは先に開いてください。
2. **{{ui:browserExtension.openFolder}}** を押します。
3. ブラウザーで `chrome://extensions`(Edge は `edge://extensions`)を開き、デベロッパーモードをオンにして、「パッケージ化されていない拡張機能を読み込む」で手順 2 のフォルダーを選びます。
4. 見ているタブでツールバーの Mighty Code アイコンを押し、**このタブを共有** を押します。ポップアップとアイコンの ✓ で結果を知らせます。

共有したタブはアプリを終了するまで最新の 5 件だけを覚え、通知で知らせます。同じ行で一覧を確認し、**{{ui:browserExtension.clear}}** で消去できます。エージェントに「共有したタブを要約して」のように頼むと、読む前にアドレスと読む内容を示す確認が表示されます。**{{ui:computer.action.allowOnce}}** を押したときだけ読みます。

- クリックや入力はしません。シークレットウィンドウでは動作せず、http・https のページだけを共有します。
- ポートは開きません。ブラウザーは Mighty Code 拡張機能にだけ接続を許可します。アプリが起動していなければ、拡張機能がそう知らせます。
- ページの文章は信頼できないデータとしてエージェントに渡します。メールや個人情報が見えるタブは共有しないでください。
- [{{ui:jarvis.computer.title}}](layout.md#computer-use) と同じ会話でだけ使えます。予約・繰り返し・ボット・リモート・委任の実行では拒否します。

### サインイン {#cli-accounts}
エージェントCLIごとに、その行でサインインします。サインインしていないCLIは行に{{ui:settings.cliAccounts.buttonLogin}}ボタンがそのまま表示され、そのほかのアカウントのボタンは行を開くと表示されます。
1. {{ui:settings.cliAccounts.buttonLogin}}をクリックします。Claudeでは、{{ui:settings.cliAccounts.buttonLoginClaude}}と{{ui:settings.cliAccounts.buttonLoginConsole}}から選びます。
2. CLIのサインインがターミナルで始まります。ブラウザで承認します。
   - {{platform:mac}} アプリ内にターミナルペインが開きます。ローカルのワークスペースが開いていないとき(初回起動時)はターミナル(Terminal.app)の新しいウインドウで開き、見ていた画面は閉じません。
   - {{platform:windows}} 別のコンソールウィンドウが開きます。ワークスペースがなくてもかまいません。
3. サインインが完了すると行の状態が変わります。変わらないときは、その行を開いて{{ui:settings.cliAccounts.refreshTooltip}}をクリックします。変更したアカウントは次のリクエストから使われます。

アカウントを変更するには行を開いて{{ui:settings.cliAccounts.buttonChange}}、サインアウトするには{{ui:settings.cliAccounts.buttonLogout}}をクリックします。{{ui:settings.components.groupAutoUpdate}}ボックスの{{ui:settings.components.autoLogin}}をオンにすると、サインインが切れたときに自動で再サインインし、失敗したリクエストを再送信します。

Claudeの行を開くと、{{ui:settings.cliAccounts.resetModelsButton}}と{{ui:settings.cliAccounts.bedrockButton}}のボタンもあります。{{ui:settings.cliAccounts.bedrockButton}}はサインインと同じ方法で、ターミナルでClaude CLIのAWS Bedrock設定ウィザードを開きます。終わったら状態を更新してください。{{platform:windows}} Windowsには{{ui:settings.cliAccounts.resetBedrockButton}}ボタンがもう1つあり、Claudeのユーザー設定をバックアップしたうえでBedrockキーとBedrockのモデル指定を削除します。

### アップデート {#cli-update}
エージェントCLIのアップデートは、アプリのアップデートとは別に行います。
- {{ui:settings.components.updateAllButton}}ボタン: インストール済みのエージェントCLIを今すぐすべてアップデートします。古いCLIの行の{{ui:setup.button.update}}ボタンも、CLIのアップデートを実行します。
- {{ui:settings.components.groupAutoUpdate}}ボックスの{{ui:settings.components.autoUpdateClis}}: アプリの起動時と、6時間ごとに確認します。
- {{ui:settings.components.autoUpdatePlugins}}: ClaudeとCodexのプラグインも一緒にアップデートします。

CLIを最初にインストールした方法(npm、Homebrewなど)をそのまま使います。CLIごとの前回のアップデートの結果はそのCLIの行を開くと表示され、プラグインのアップデートの結果は{{ui:settings.components.groupPlugins}}グループの下に表示されます。

アプリには Mighty Code チームが作った Claude Code プラグイン(`mighty-workflow`: 複数のタスクをサブエージェントで並列に実装する `parallel-subagents` スキル)も含まれています。Claude CLI があれば、アプリを開いて少し後にこのプラグインをユーザー範囲にインストールするので、ターミナルで実行した `claude` でも使えます。アプリのアップデートで新しいバージョンが入るとアップデートします。削除したプラグインは、新しいバージョンが出るまで再インストールしません。

## アプリ情報 {#about}
{{ui:settings.nav.about}}タブでは、アプリをアップデートし、データの保存場所を確認します。
- {{ui:settings.appUpdate.sectionTitle}}: 現在のバージョン、自動アップデートのスイッチ、状態とボタン、リリースノートがあります。[アップデート](getting-started.md#update)を参照してください。たたまれた{{ui:settings.advancedTitle}}には{{ui:settings.appUpdate.manifestUrlAddressLabel}}の欄と署名の説明があり、アドレスを入力してあれば最初から開いています。
- {{ui:settings.appInfo.sectionTitle}}: {{ui:settings.appInfo.openHelpButton}}ボタンと{{ui:settings.appInfo.stateLocationLabel}}があります。{{ui:settings.appInfo.stateLocationLabel}}はアプリの設定と履歴があるフォルダで、Macでは{{ui:menu.showInFinder}}、Windowsでは{{ui:menu.showInExplorer}}ボタンで開きます。

![[settings-about]]

### 診断パッケージ {#diagnostics}
バグを報告するときは、{{ui:diagnostics.settings.sectionTitle}}ボックスの{{ui:diagnostics.settings.export}}ボタンで診断パッケージを作成して添付してください。保存先を選ぶと zip ファイルが 1 つ作られ、完了するとファイル名と Finder（Windows ではエクスプローラー）で表示するボタンが現れます。

- 含まれるもの: アプリのログ（アプリのログとその前のファイル、バックグラウンドボット、起動段階、パフォーマンス記録のそれぞれ最後の 2 MB）、アプリのバージョン、インストール済み CLI のバージョン、OS とアーキテクチャ、設定の概要（オンの機能とワークスペース・ペインの数）、そして何が含まれたかを記した `manifest.json`。
- 取り除くもの: API キー、トークン、パスワード、ペアリングキー、Authorization ヘッダー、アドレス内のユーザー名とパスワード、メールアドレス、パス内のユーザー名（ホームフォルダーは `~`）。`manifest.json` にファイルごとに取り除いた値の数が記されます。
- 含めないもの: 会話、リクエストと返答、ファイルの内容、ワークスペースとペインの名前、パス、環境変数。
- アプリはパッケージをどこにも送信しません。送る前に zip を開いて確認できます。
