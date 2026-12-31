---
title: よくある質問とトラブルシューティング
order: 13
section: faq
---
## リクエストを送信できない {#cannot-send}
- 入力欄の下に、送信できない理由が表示されます。CLIがインストールされていない場合やサインインが必要な場合は、{{ui:menu.settings}} → {{ui:settings.nav.tools}}を確認してください。
- ターミナルペインにはファイルを添付できません。AIのペインを使ってください。
- 実行中に押した{{kbd:Enter}}は、初期設定ではすぐには送信されずキューに入ります。入力欄の下の{{ui:composer.busySend.title}}でエージェントを選んでおくと、そのエージェントの新しいworktreeですぐ実行します。[実行中に続けてリクエストする](agent-pane.md#queue)を参照してください。

## モデルの一覧に使いたいモデルがない {#model-missing}
1. モデルのチップを開き、{{ui:composer.model.refresh}}をクリックします。
2. それでも表示されない場合は、{{ui:settings.nav.tools}}タブのClaudeの行で{{ui:settings.cliAccounts.resetModelsButton}}ボタンをクリックします。
3. 独自に使うモデル名は、{{ui:settings.nav.models}}タブの{{ui:settings.phaseModels.registeredTitle}}に追加できます。

## サインインが何度も切れる {#login}
{{ui:settings.nav.tools}}タブの{{ui:settings.cliAccounts.autoLoginToggle}}をオンにしてください。切れた時点で再サインインを始め、失敗したリクエストを再送信します。[サインインが切れたとき](approvals.md#login-recovery)を参照してください。

## ハングルの入力が字母に分解される {#korean-input}
メニューバーの{{ui:menu.workspace}}メニューで{{ui:menu.reconnectInputMethod}}を選んでください。それでも続く場合は、{{ui:menu.saveInputDiagnostics}}で診断ファイルを保存してお知らせください。

> [!warning]
> アプリの実行中に、アプリのファイルを上書きしたり、アプリを2つ起動したりしないでください。macOSの入力メソッドとの接続が切れ、ハングルが字母に分解されることがあります。アップデートは、ダウンロード済みのものをアプリが終了時にインストールするのに任せるか、アプリ内の{{ui:settings.appUpdate.restartNowButton}}を使ってください([アップデート](getting-started.md#update))。

## Antigravityがコマンドやファイルの書き込みを拒否する {#antigravity-denied}
Antigravityは作業の途中で確認できないため、確認が必要な操作を飛ばしてターンを終えます。するとペインに、拒否した操作を並べたカードが表示されます。{{ui:permission.allowOnce}}または{{ui:antigravity.permission.allowAlways}}を押すと、同じ会話で続きが進みます。ルールのファイルを自分で編集する必要はありません。[Antigravityの権限カード](approvals.md#antigravity-permission)を参照してください。

## Antigravityカードの{{ui:antigravity.permission.allowAlways}}がオフになっている {#antigravity-once-only}
コマンドをつなぐ、パイプやリダイレクトを使う、またはデータを消す可能性があるコマンドは{{ui:permission.allowOnce}}しかできません。ルールはそのテキストで始まるすべてのコマンドを許可するため、そのようなルールを残しておくのは危険だからです。[Antigravityの権限カード](approvals.md#antigravity-permission)を参照してください。

## スマートフォンが接続できない {#phone}
- コンピュータの{{ui:settings.remote.navTitle}} › {{ui:settings.remote.phoneTab}}タブで、{{ui:settings.mobileRemote.allowToggle}}(Windowsでは{{ui:windows.mobile.allow}})がオンになっているかを確認します。
- 状態が「リレーに接続中」のまま止まっている場合は、{{ui:settings.mobileRemote.reconnectButton}}ボタンをクリックします。
- スマートフォンの{{ui:phone.tabs.hosts}}タブに{{ui:phone.hosts.reachability.unauthorized}}と表示される場合は、コンピュータでキーを作り直したか、このスマートフォンの接続を解除しています。QRコードで接続し直してください。
- コンピュータがスリープ中の場合は接続できません。電源に接続していれば、エージェントの作業中は自動でスリープしませんが（{{ui:settings.keepAwake.toggle}}）、ふたを閉じたとき、バッテリーで使っているとき、自分でスリープさせたときはスリープします。作業がないときも接続したい場合は、OS のスリープ設定を変えてください（[スリープさせない](settings.md#keep-awake)）。
- 0.4.58より前に接続したスマートフォンに通知が届かない場合は、QRコードで一度接続し直してください。既定のリレーが新しいサーバーに変わりました([通知](phone.md#notifications))。

## ペインを閉じると会話は消えますか？ {#history}
いいえ。会話の履歴はCLIのセッションとして残ります。同じフォルダでエージェントのペインを新しく追加するときに{{ui:resume.choice.resume}}ボタンを選ぶと、続きから再開できます。[以前のセッションを続ける](layout.md#resume)を参照してください。

## ペインが多く会話が長くても遅くなりませんか？ {#many-panes}
遅くならないように作られています。画面はペインごとに最新のブロックだけを持ちます（表示中のペインは120個、別のタブに隠れたペインは24個）。会話を上にスクロールすると先頭に以前のブロック数が表示され、先頭に近づくと100個ずつ読み込みます。読んでいた位置はそのままです。長いツール出力はブロックを開いたとき、画像は画面に入ったときだけ受け取ります。使っていないワークスペースのペインはしばらくするとディスクに移り、開くと戻ります。アプリがペインごとに残すブロックは最新400個までで、会話全体はCLIのセッションに残ります。ペインメニューの{{ui:pane.menu.copyLog}}は画面に見えている部分ではなく、アプリが持つ履歴全体をコピーします。

## データはどこに保存されますか？ {#data}
アプリの設定と履歴は、このコンピューターにのみ保存されます。保存場所は、{{ui:settings.nav.about}}タブの{{ui:settings.appInfo.stateLocationLabel}}で確認できます。AIへのリクエストは、各CLIがそれぞれの会社のサービスに送信します。モバイルリモートを使う場合、内容は暗号化されたままリレーを通過します。
