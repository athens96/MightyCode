---
title: エージェントペイン
order: 3
section: agent-pane
---
エージェントペインは、Claude、Codex、Antigravity、pi、opencode、Hermesのいずれかと会話するペインです。下部の入力欄にリクエストを書き、上部で進行状況と結果を確認します。

![[agent-basic]]

## リクエストを送信する {#send}
1. 入力欄にやってほしいことを書きます。
2. {{kbd:Enter}}を押すか、送信ボタンをクリックします。改行するには{{kbd:⇧Enter}}を押します。
3. 実行中は送信ボタンの位置に停止ボタンが表示されます。止めるにはそのボタンをクリックします。

日本語入力のように変換中の文字があるときに押した{{kbd:Enter}}は、送信せずに変換の確定だけを行います。

入力欄の最初の行で {{kbd:↑}} を押すと、このペインで直前に送ったリクエストが入ります。続けて押すとさらに前のリクエストへ戻ります。最後の行で {{kbd:↓}} を押すと次の（より新しい）リクエストへ進み、最新のリクエストの次には入力中だった文字がそのまま戻ります。呼び出したリクエストを編集すると、それが入力中の文字になります。

送ったリクエストには、時刻の横に送信元が表示されます。{{ui:transcript.source.desktop}}、{{ui:transcript.source.phone}}、{{ui:transcript.source.web}}、{{ui:transcript.source.computer}}、{{ui:transcript.source.cli}}、{{ui:transcript.source.messenger}}、{{ui:transcript.source.bot}}、{{ui:transcript.source.automation}}、{{ui:transcript.source.loop}}、{{ui:transcript.source.agent}} のいずれかで、分かる場合は端末の名前が付きます(例: 「スマートフォン · Galaxy」)。Mighty フローのリクエストブロック、スマートフォン、Web でも同じです。この情報は会話の記録と一緒に保存され、アプリを開き直しても残ります。0.8.11 より前に送ったリクエストには表示されません。

![[composer]]

### 依頼にレイアウトや計画を追加する {#workbench}
入力欄の下のツールバーにボタンが二つあります。先に依頼を入力すると押せます。ペインが狭いとアイコンだけが表示されます。

- {{ui:composer.studio.title}}でカードやリストを比較します。{{ui:composer.studio.widget}}では三つの配置と明暗を試せます。例の数値は下書きに入りません。設定済みのスキルや MCP を選ぶと、接続済みの場合のみ利用するよう依頼します。設定を開くとスタジオは閉じます。
- {{ui:composer.sequence.title}}で範囲や途中の作業を編集し、追加や矢印での並べ替えができます。最初の確認と最後の検証は固定です。{{ui:composer.sequence.review}}で順序と範囲を確認します。

{{ui:composer.studio.apply}}でこのペインの原文に選択内容を追記します。キャンセルすると下書きは変わりません。内容を確認して自分で送信してください。

同じペインで下書きを変更せずに開き直すと、配置や計画を編集または削除できます。手動で変更した下書きは新しい依頼として扱います。

### 実行中に続けてリクエストする {#queue}
タスクの実行中でも、次のリクエストを書けます。入力欄に文字があると、停止ボタンの横に送信ボタンと同じ丸いボタンが表示されます。
- {{kbd:Enter}}または{{ui:queue.add}}ボタン: 次のリクエストとしてキューに入れます。現在のタスクが終わると順番に実行します。1つのペインに16件まで入れられます。下の{{ui:composer.busySend.title}}でエージェントを選んであれば、代わりにそのエージェントで新しいworktreeですぐ実行します。
- {{ui:composer.busySend.title}}: 実行中だけ表示される選択で、文字を入力すると送信ボタンとひとつにつながり[対象 ▾ | ↑]の形になります(入力がないときは小さなカプセルとして単独で表示されます)。対象が{{ui:composer.busySend.queue}}のときだけ、その左に{{ui:queue.worktree}}ボタンが別に表示され、worktreeを選んでいると送信ボタンが同じことをするので隠れます。{{ui:composer.busySend.queue}}ならリストのアイコン、エージェントを選んでいればそのエージェントのアイコンが表示され、ポインタを合わせると今の選択が表示されます。{{ui:composer.busySend.queue}}(既定)と、このペインが子として始められるエージェントごとの「worktree · Codex」のような項目があります(Claude、Codex、Antigravity)。CLIがインストール・サインインされていない、または合うモードがない項目はグレーになり、理由が表示されます。選んだ値によって、{{kbd:Enter}}と丸いボタンはリクエストをキューに入れるか、このペインの隣にそのエージェントの子ペインを開いて新しいworktreeですぐ実行します。入力欄の案内とボタンの名前もそれに合わせて変わります。選んだ値はアプリを終了するまでペインごとに覚えています。テキストがなく添付ファイルだけのリクエストはキューに入ります。
- {{kbd:⌘Enter}}(Windowsでは{{kbd:Ctrl+Enter}})または{{ui:queue.worktree}}ボタン: {{ui:composer.busySend.title}}に関係なく、いつもこのペインのエージェントを使います。MightyオーケストレーションがオンのClaudeペイン、または子がファイルを変更できるモードのCodex・Antigravityペインが、コミットのあるブランチのgitリポジトリにあるときは、このペインの隣に専用のgit worktreeを持つ新しい子ペインを開いてすぐに実行します。実行中のタスクはそのまま続き、子が終わったらサイドバーのカードで結果をマージします([新しいworktreeで実行する](delegation.md#worktree))。
- 子ペイン、そのようなリポジトリの外のペイン、Mightyオーケストレーションをオフにしたペインでは、{{kbd:⌘Enter}}も{{kbd:Enter}}と同じようにキューに入れます。このペインのエージェントが今のモードでは子を作れなくても別のエージェントなら作れるときは、{{kbd:⌘Enter}}はキューに入れますが、{{ui:composer.busySend.title}}と下の{{ui:queue.runNow}}のエージェント選択で、そのエージェントの子ペインで実行できます。子を作れないときや始められないときも、テキストはキューに入ります([新しいworktreeで実行する](delegation.md#worktree))。送ったテキストが実行中のタスクに割り込むことはもうありません。以前の記録のMighty表示には、そうしたテキストがオレンジ色の{{ui:graph.block.steer}}ブロックとして残っています。実行中のClaudeの親にそのまま届いた委任の通知は、同じ色の{{ui:graph.block.delegationNotice}}ブロックとして表示されます([通知と保留](delegation.md#notices))。
- キューの各リクエストには、✕の隣に{{ui:queue.runNow}}ボタンがあります。新しいworktreeを作れる場所({{kbd:⌘Enter}}の条件か、別のエージェントなら子を作れるペイン)では、そのリクエストを新しい子ペインですぐに実行し、実行中のタスクはそのまま続きます。ボタンの前のエージェント選択(既定はこのペインのエージェント)で別のエージェントを選ぶと、そのエージェントの子ペインで実行します。ボタンのツールチップが、どちらになるかを教えてくれます。テキストがなく添付ファイルだけのリクエストは、worktreeには行きません。
- worktreeを作れない場所では、このペインで処理します。エラーで止まったペインのように待機中なら、そのリクエストをすぐに始めます。Claudeの応答が終わってバックグラウンドタスクだけを待っているペインでは、リクエストが実行中のClaudeにそのまま届き、Mighty表示に{{ui:graph.block.steer}}ブロックとして表示されます(添付のあるリクエストはタスクが終わるまで待ちます)。それ以外ではボタンがグレーになり、ツールチップが理由を教えてくれます。今のタスクが先に終わる必要がある、このペインに保留された項目が先に送られる、CLIの更新中、のいずれかです。そのリクエストは順番を待ちます。Antigravityのカードの続きのリクエストは、いつも自分のペインでだけ実行されます。
- キューのリクエストは鉛筆ボタン（{{ui:queue.edit}}）でその場で文を編集できます。{{kbd:Enter}}で保存、{{kbd:Esc}}で取り消します（{{kbd:Shift+Enter}}は改行）。添付ファイルとモードはそのままで、文を空にすると保存されません。許可したカードの続きのリクエストは編集できません。
- ↑・↓ボタン（{{ui:queue.moveUp}}・{{ui:queue.moveDown}}）、または行を選んだまま{{kbd:↑}}・{{kbd:↓}}キーで順番を変えます。一番上のリクエストが次に実行され、キューは新しい順番で実行します。保留された行は常に一番上にあり、編集も移動もできません。

タスクを停止すると、待機中のリクエストもキャンセルされます。ただし、バックグラウンドの作業だけを待っているペインで停止すると、キューはそのまま残り、最初のリクエストがすぐに始まります。アプリを開き直すとキューは空になります。

## 入力欄のツール {#composer}
入力欄の下の行には、左から添付、モデル、思考レベル、権限、その他の実行設定(…)が並んでいます。ペインの幅が狭いと、一部が1つのメニューにまとめられます。実行中は変更できず、変更した値は次のリクエストから適用されます。

{{ui:compare.menu}}: 待機中のペインでは送信ボタンの右クリックメニュー、実行中のペインでは {{ui:composer.busySend.title}} メニューにあります。入力欄の依頼を同じ基準コミットから複数のエージェントに同時に任せ、結果を並べて比べます([比較実行](delegation.md#compare))。

### モデル {#model}
モデルのチップをクリックすると、{{ui:composer.label.runner}}(Claude、Codex、Antigravity、pi、opencode、Hermes)と{{ui:composer.label.model}}を選べます。一覧が正しくない場合は{{ui:composer.model.refresh}}をクリックしてください。エージェントを変更すると、会話は新しく始まります。

### 思考レベル {#effort}
{{ui:composer.effort.label}}は、モデルがどれだけ深く考えるかを決めます。Auto、Low、Medium、High、XHigh、Maxから選びます。モデルが対応している段階だけが表示されます。Codexのモデルが対応していれば{{ui:composer.effort.ultra}}もあります。最も深く考え、作業の一部をCodex自身のサブエージェントに任せることがあるため、使用量が増えることがあります。対応するCodexモデルでは、{{ui:composer.effort.persistent}}を選ぶと時間をかけて結果の検証と改善を続けます。使用量が増えることがあります。Antigravityにはなく、piはOff、Minimal、Low、Medium、High、XHighで、opencodeはモデルが提供するバリアントのLow、Medium、High、Maxで、HermesはLow、Medium、High、XHigh、Maxです。

### 作業の権限 {#permission}
権限は、エージェントが確認なしで行える作業の範囲です。

| エージェント | 選べる権限 |
|---|---|
| Claude | {{ui:permission.label.claude.plan}} · {{ui:permission.label.claude.default}} · {{ui:permission.label.claude.acceptEdits}} · {{ui:permission.label.claude.auto}} · {{ui:permission.label.claude.fullAccess}} |
| Codex | {{ui:permission.label.defaultCodex}} · {{ui:permission.label.onRequest}} · {{ui:permission.label.acceptEditsCodex}} · {{ui:permission.label.fullAccess}} |
| Antigravity | {{ui:permission.label.default}} · {{ui:permission.label.plan}} · {{ui:permission.label.acceptEdits}} · {{ui:permission.label.fullAccess}} |
| pi | {{ui:permission.label.defaultCodex}} · {{ui:permission.label.fullAccess}} |
| opencode | {{ui:permission.label.default}} · {{ui:permission.label.plan}} · {{ui:permission.label.acceptEdits}} · {{ui:permission.label.fullAccess}} |
| Hermes | {{ui:permission.label.default}} · {{ui:permission.label.acceptEdits}} · {{ui:permission.label.fullAccess}} |

- Claudeの{{ui:permission.label.claude.default}}、Codexの{{ui:permission.label.onRequest}}、{{ui:permission.label.fullAccess}}以外のopencodeのすべてのモード、Hermesのファイル変更と危険なコマンドでは、追加の権限が必要になったときにペイン内で許可を求めます。[許可と質問](approvals.md#permission)を参照してください。
- {{ui:permission.label.claude.auto}}は、インストールされているClaude CLIが対応している場合にのみ表示されます。Codexの{{ui:permission.label.onRequest}}は、対応していない古いCodexでは表示されません。
- {{ui:permission.label.claude.fullAccess}}と{{ui:permission.label.fullAccess}}は、プロジェクト外のファイルやコマンドにもアクセスします。本当に必要なときだけ使ってください。

### Antigravity {#antigravity}
GoogleのエージェントはAntigravity CLI(`agy`)で動きます。AntigravityはClaudeやGPT-OSSのモデルも実行できます。

- インストール: Macでは`curl -fsSL https://antigravity.google/cli/install.sh | bash`を実行すると、`~/.local/bin`に`agy`が入ります。WindowsではPowerShellで`irm https://antigravity.google/cli/install.ps1 | iex`を実行すると、`%LOCALAPPDATA%\agy\bin`に`agy.exe`が入ります。アップデートはアプリが`agy update`で行います。
- サインイン: ターミナルペインで`agy`を一度実行し、ブラウザでGoogleアカウントにサインインします。{{ui:settings.nav.tools}}タブの{{ui:settings.cliAccounts.buttonLogin}}をクリックすると、アプリが代わりに実行します。Antigravityにはサインアウトのコマンドがないため、アカウントを切り替えるには`agy`の中で`/logout`を使います。
- 権限: Antigravityはアプリの中で確認できません。{{ui:permission.label.default}}はagyに保存されたAgent Modeに従います(agyの`/config`で変えていなければレビュー)。ワークスペースのファイルは読めますが、確認が必要なファイル編集とシェルコマンドは拒否し、ターンを終えてから、拒否した操作を権限カードで尋ねます。{{ui:permission.allowOnce}}または{{ui:antigravity.permission.allowAlways}}を押すと、同じ会話で続きが進みます([Antigravityの権限カード](approvals.md#antigravity-permission))。{{ui:permission.label.plan}}はagy自身のフォルダに計画を書き、プロジェクトを変更せずに止まります。実行するには、次のリクエストを別のモードで送ってください。あらかじめ許可しておきたい操作は、`~/.gemini/antigravity-cli/settings.json`の`permissions.allow`に許可ルール(例: `command(git status)`。ルールはそのテキストで始まるすべてのコマンドを許可するので、できるだけ狭く)を自分で追加するか、{{ui:permission.label.acceptEdits}}(ファイル編集)または{{ui:permission.label.fullAccess}}(すべて許可)を選んでください。
- Antigravityのモデルは名前に思考の深さが含まれているため、{{ui:composer.effort.label}}を別に選びません。
- {{ui:graph.view.mighty}}表示はClaudeやCodexと同じです。Antigravityが起動したサブエージェントはリクエストの下にそれぞれのブロックになり、その内容(受けた指示、メッセージ、ツール呼び出し、送り返した答え)は`~/.gemini/antigravity-cli`(Windowsでは`%USERPROFILE%\.gemini\antigravity-cli`)に残るサブエージェント自身の記録から読みます。読んだファイルは名前だけが表示され、中身は写しません。会話の以前のリクエストも同じ記録から読み込み、{{ui:resume.choice.resume}}にはこのフォルダのAntigravityの会話が表示されます。
- 以前Gemini CLIで実行していたペインは、履歴はそのままですが次のリクエストから新しい会話になり、Gemini CLIのモデルを選んでいた場合は既定に戻ります。

### pi {#pi}
pi(`pi`)は、多くのモデル提供元で使えるオープンソースのコーディングエージェントCLIです。

- インストール: {{ui:setup.title}}画面からインストールします(HomebrewとNode.jsがなければ先にインストールします)。自分でインストールするなら`npm install -g @mariozechner/pi-coding-agent`を実行します。アップデートはアプリが`pi update self`で行います。
- サインイン: {{ui:settings.nav.tools}}タブの{{ui:settings.cliAccounts.buttonLogin}}を押すと、`pi`を実行するターミナルペインが開きます。そこで`/login`と入力し、サブスクリプション(Claude Pro/Max、ChatGPT、GitHub Copilot)またはAPIキーを選びます。環境変数のAPIキー(`ANTHROPIC_API_KEY`など)や`~/.pi/agent/auth.json`に保存された認証情報もサインイン済みと見なします。サインアウトはpiの中で`/logout`と入力します。
- モデル: サインインすると、`pi --list-models`の一覧が「提供元/モデル」の名前で表示され、先頭の項目はpi自身の設定に従います。思考機能のないモデルでは{{ui:composer.effort.label}}は表示されません。段階はOff、Minimal、Low、Medium、High、XHighです。
- 権限: piには承認ウィンドウがないため、モードは2つです。{{ui:permission.label.defaultCodex}}モードは読み取りツール(read、grep、find、ls)だけを有効にします。{{ui:permission.label.fullAccess}}モードはすべてのツールを確認なしで使い、プロジェクトの外にも触れられます。
- リクエストごとにペインの作業フォルダで`pi --mode rpc`を実行し、ペインのセッションを引き継ぎます。セッションは`~/.pi/agent/sessions`に保存され、{{ui:resume.choice.resume}}にもこのフォルダのpiセッションが表示されます。
- 質問: piには質問ツールがないため、アプリが実行のたびに`ask_user`ツールを拡張機能として追加します（`~/.pi`の設定は変更しません）。piがこのツールで質問すると[質問カード](approvals.md#questions)が表示され、答えると同じリクエストが続きます。ほかの拡張機能が開く選択・確認・入力のダイアログも同じカードで表示されます。
- まだできないこと: piのペインは[Mighty Orchestration](delegation.md)に参加せず、[リモートワークスペース](remote.md)では開けず、承認カードもありません。

### opencode {#opencode}
opencode(`opencode`)は、多くのモデル提供元で使えるオープンソースのコーディングエージェントCLIです。自社サービスopencode Zenの無料モデルはサインインなしでも使えます。

- インストール: {{ui:setup.title}}画面からインストールします(HomebrewとNode.jsがなければ先にインストールします)。自分でインストールするなら`npm install -g @opencode/cli`を実行します。アプリはOpenCode 2を使います。MacにOpenCode 1があると古いものとして表示され、セットアップ画面からインストールするとnpmの`opencode-ai`を先に削除します。アップデートはアプリが`opencode upgrade`で行います。
- サインイン: {{ui:settings.nav.tools}}タブの{{ui:settings.cliAccounts.buttonLogin}}を押すと、`opencode auth login`を実行するターミナルペインが開きます。そこで提供元を選び、そのサブスクリプションでサインインするかAPIキーを入力します。opencodeが保存したサインイン(`opencode auth list`)や環境変数のAPIキー(`ANTHROPIC_API_KEY`など)もサインイン済みと見なし、どちらもなければopencode Zenの無料モデルだけが表示されます。ログアウトはターミナルで`opencode auth logout`を実行します。
- モデル: `opencode models`の一覧が「提供元/モデル」の名前で表示され、先頭の項目はopencode自身の設定に従います。
- 権限: 選んだモードがそのリクエストだけのopencode自身のルールになり、ルールが確認に残した操作はClaudeと同じくペインに承認カードとして届きます。{{ui:permission.label.default}}はファイルの編集、コマンド、Web、プロジェクト外へのアクセスの前に確認し、{{ui:permission.label.acceptEdits}}はファイルの編集を確認せず、{{ui:permission.label.plan}}はファイルを編集しないopencodeのplanエージェントで実行し、{{ui:permission.label.fullAccess}}は確認しません。
- リクエストごとにペインの作業フォルダで`opencode acp`(OpenCode 2、Agent Client Protocol)を実行し、ペインのセッションを引き継ぎます。セッションはopencodeの`opencode.db`に保存され、{{ui:resume.choice.resume}}にもこのフォルダのopencodeセッションが表示されます。使用量にはセッションの費用、使用中のコンテキスト、リクエストのトークンが表示されます。
- 質問: opencodeが`question`ツールで質問すると[質問カード](approvals.md#questions)が表示され、答えると同じリクエストが続きます。カードで{{ui:phone.questionnaire.cancel}}をクリックすると、opencodeはそのリクエストを終了します。
- まだできないこと: opencodeのペインは[Mighty Orchestration](delegation.md)に参加せず、[リモートワークスペース](remote.md)では開けません。

### Hermes {#hermes}
Hermes(`hermes`)は、Nous ResearchのオープンソースのエージェントCLI(Hermes Agent)です。Nous Portal、OpenRouter、Anthropic、OpenAIなど多くのモデル提供元を使えます。

- インストール: {{ui:setup.title}}画面からインストールします(Gitがなければ先にインストールします)。公式のインストールスクリプトが専用のPython環境と一緒に`~/.hermes`へインストールし、ブラウザツールもダウンロードするため数分かかります。自分でインストールする場合は、Macでは`curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash`を、WindowsではPowerShellで`irm https://hermes-agent.nousresearch.com/install.ps1 | iex`を実行します。アップデートはアプリが`hermes update`で行います。
- サインイン: {{ui:settings.nav.tools}}タブの{{ui:settings.cliAccounts.buttonLogin}}ボタンをクリックすると、`hermes model`を実行するターミナルペインが開きます。そこでモデルの提供元を選び、サインインするかAPIキーを入力してから、既定のモデルを選びます。アプリが読むのは、Hermesが資格情報を見つけた提供元の名前だけです。資格情報を消すにはターミナルで`hermes auth`を使います。
- モデル: 最初の項目はHermes自体の設定(`hermes model`で決めた既定のモデル)に従います。Hermesはセッションを開いて初めてモデル一覧を示すため、最初のリクエストを送ったあとから`提供元:モデル`の一覧が表示されます。
- 権限: {{ui:permission.label.default}}はファイルを変更するたびにペインの承認カードで確認し、{{ui:permission.label.acceptEdits}}は作業フォルダ内の変更を確認せず、{{ui:permission.label.fullAccess}}はHermesの`--yolo`で危険なコマンドも確認しません。危険なコマンド(`rm -rf`など)はHermesの承認設定(`approvals.mode`)に従ってカードで確認し、それ以外のコマンドと読み取りは確認しません。計画専用のモードはありません。{{ui:permission.label.fullAccess}}はセッション開始時に決まるため、すでに始めたセッションには新しい会話から適用されます。
- リクエストごとにペインの作業フォルダで`hermes acp`(Agent Client Protocol)を実行し、ペインのセッションを引き継ぎます。実際の作業はHermesのゲートウェイ(バックグラウンドプロセス)が行い、必要なときに自動で起動し、使われなくなると終了します。セッションは`~/.hermes/state.db`に保存され、{{ui:resume.choice.resume}}にもこのフォルダのHermesセッションが表示されます。使用量にはセッションの累計トークンと使用中のコンテキストが表示され、費用はHermesが知らせません。
- 質問: Hermesがclarifyツールで質問すると[質問カード](approvals.md#questions)が表示され、答えると同じリクエストが続きます。Hermesはエディタ接続（ACP）ではこのツールを既定でオフにしているため、最初のHermesリクエストの前に、アプリがHermesの設定の`platform_toolsets.acp`という1項目を`hermes config set`でオンにし、記録に残します。自分で保存したリストがある場合は変更しません。新しい会話から適用され、元に戻すにはターミナルで`hermes config unset platform_toolsets.acp`を実行します。Hermesが回答を待つのは一定時間（既定で90秒）だけです。その後はカードが閉じ、Hermesは回答なしで先に進みます。
- まだできないこと: Hermesのペインは[Mighty Orchestration](delegation.md)に参加せず、[リモートワークスペース](remote.md)では開けません。

### その他の実行設定 {#run-settings}
…ボタンをクリックすると{{ui:settings.run.title}}が開きます。
- Claude: {{ui:settings.run.maxTurnsLabel}}と{{ui:settings.run.maxBudgetLabel}}。空欄にすると上限を設けません。
- Codex: {{ui:settings.run.webSearchLabel}}の設定と{{ui:settings.run.shellNetworkToggle}}。入力欄のFastチップは、対応しているモデルとアカウントでより速く応答しますが、使用量が多くなります。

値を変更したら{{ui:settings.run.applyButton}}をクリックします。

![[composer-settings]]

### ファイルと画像の添付 {#attachments}
クリップのボタンをクリックするか、ファイルを入力欄にドラッグ&ドロップするか、{{kbd:⌘V}}で画像を貼り付けます。
- 最大8個、1ファイルあたり5 MiB、合計8 MiBまで添付できます。画像(PNG・JPEG・GIF・WebP)、PDF、テキストファイルはその形式のまま、それ以外のファイルはバイナリファイルとして渡されます。
- 送信前にプレビューして、1つずつ外せます。添付だけを送信することもできます。
- ターミナルペインには添付できません。

### 送り先 {#ask-target}
スマートフォンアプリでは、oh-my-claudecodeがインストールされたClaudeペインの入力欄に{{ui:composer.ask.menuLabel}}スイッチが表示されます。インストール済みの他のCLI(Codex、Antigravityなど)が一覧に並び、1つ選ぶと、以降のリクエストはoh-my-claudecodeの`ask`を通ってそのCLIに送られます。答えはClaudeの返信の中に戻ってきます。{{ui:composer.ask.claude}}を選ぶと、これまでどおりClaudeに送ります。MacとWindowsアプリの入力欄にはこのスイッチがなく、そこから送ったリクエストはいつもそのペインのエージェントに届きます。別のエージェントに任せるには[{{ui:composer.busySend.title}}](#queue)かキューの行のエージェント選択を使います。
- 他のCLIに尋ねている間は、添付を送れません。
- oh-my-claudecodeは、選んだCLIを承認の確認とサンドボックスをオフにして起動します。そのためそのCLIは、確認なしにこのフォルダのファイルを変更したり、コマンドを実行したりできます。Mighty Codeの権限モードと承認カードが及ぶのは、それを起動するClaudeの手順だけです。CLI を選んでいる間、入力欄にこの警告が 1 行で表示されます。
- Windowsでは、古いバージョンのoh-my-claudecodeはAntigravityへの質問を断ります。そう返ってきたら、oh-my-claudecodeを更新するか、Gemini CLIを使ってください。
- `/`で始まる文章は、そのままClaudeに送られます。

### スラッシュコマンド {#slash}
入力欄に`/`を入力すると、コマンドの一覧が表示されます。{{kbd:↑}}{{kbd:↓}}で選び、{{kbd:Enter}}か{{kbd:Tab}}で入力し、{{kbd:Esc}}で閉じます。

| コマンド (Claudeの場合) | 動作 |
|---|---|
| `/model` | {{ui:slash.builtin.model}} |
| `/permissions` | {{ui:slash.builtin.permission}} |
| `/clear` | {{ui:slash.builtin.newConversation}} |
| `/cost`, `/usage` | {{ui:slash.builtin.usage}} |
| `/plugin` | {{ui:slash.builtin.plugin}} |
| `/config` | {{ui:slash.builtin.settings}} |
| `/rename` | {{ui:slash.builtin.rename}} |
| `/help` | {{ui:slash.builtin.help}} |
| `/advisor` | {{ui:slash.builtin.advisor}} |
| `/committee` | {{ui:slash.builtin.committee}} |

CodexとAntigravityでは名前が少し異なります(例: Codexの`/new`、`/approvals`、`/status`、Antigravityの`/usage`、`/config`)。一覧にない`/名前`は、CLIのスキル、ユーザーコマンド、プラグインのコマンドとしてそのまま渡されます。Antigravityのスキルもこうして実行され、一覧にはagyに入っているスキル、`~/.gemini/antigravity-cli/skills`の自分のスキル、フォルダの`.agents/skills`が表示されます。piは`/new`、`/session`、`/settings`、opencodeとHermesは`/new`、`/usage`、`/settings`を使います。`/help`はどのエージェントでも、このペインで使えるコマンドをアプリが直接表示します。`/skills`のようなAntigravity自身の読み取り専用コマンドは、ターミナルで`agy -p "/skills"`のように別に実行したときだけ答えるため、アプリではagyのエラーで終わります。

### ほかのエージェントの意見 {#advisor}
`/advisor`は、この画面の最後の計画（あれば）、最後の結果、最後のリクエストで変わったファイルの要約を別のエージェントに送り、意見を受け取ります。`/advisor codex この計画で大丈夫？`のようにエージェントと質問を付けられます。エージェントを省くと、この画面とは別の、インストールしてログインした最初のエージェント（Claude、Codex、Antigravity、piの順）に聞きます。`/committee`は2つのエージェントに同じ質問を送り、意見を2つ並べて表示します。共通点や違いの要約はしません。

- 意見を出すエージェントは1回だけ、読み取り専用で実行されます（Claudeは計画モードと読み取りツールのみ、Codexは読み取り専用サンドボックス、Antigravityは計画モードとサンドボックス、piは読み取りツールのみ）。ファイルを変えたりコマンドを実行したりせず、セッションも残しません。opencodeとHermesは1回の実行で承認を自分で通すため選べません。
- 送る内容はサイズを減らし、秘密に見える行を削除します。答えは画面の下に意見カードとして付き（エージェント、モデル、分かれば費用）、{{ui:advisor.card.insert}}で入力欄に入れてこの画面のエージェントに反映を頼めます。費用は使用量の記録にこの画面のワークスペースとして入ります。

### 通知 {#notices}
ウィンドウ下部のステータスバーのベルを押すと、ウィンドウの右側に{{ui:notice.title}}が開きます。ベルには未読数が付きます。上部にタブが三つあります。

- **{{ui:notice.tab.general}}**：ワークスペースでエージェントが作業を終えるたびに（完了でも失敗でも）一つずつ残ります。ペイン名とワークスペース、終わった時刻とかかった時間、状態、エージェントが最後に言ったことの最初の一文、受けたリクエストがカードに表示されます。自分で止めた実行と、ボットのスケジュール・トリガーによる実行は残りません（ボットの実行は{{ui:notice.tab.bots}}にレポートとして残ります）。完了・失敗で絞り込め、日付ごとに新しいものが上に来ます。
- **{{ui:notice.tab.bots}}**：ボットが残したレポートです。下のボットの節のレポートの説明と同じです。
- **{{ui:notice.tab.events}}**：[トリガー](settings.md#schedules)に届いたイベントが最新 200 件まで残ります。カードにはイベントの種類 (`github.pr.opened` のような type)、何についてか (`PR#412` のような subject)、どこから来たか (source)、時刻とタイトルが表示され、実行したトリガーがあれば緑の点、すべて飛ばしたなら黄色の点が付きます。カードを開くと、そのイベントを受けたトリガーごとに ✓ 実行か ✗ 理由 (合わなかった条件と実際の値、ボットがおやすみ中、予算超過) が表示され、条件に使えるフィールドも見られます。{{ui:automation.events.replay}}はそのイベントでそのトリガーをもう一度実行します。条件はもう一度確認され、承認と権限はいつもどおりで、削除したトリガーは実行しません。上の{{ui:automation.events.clear}}で一覧を空にします。MCP ポーリングのトリガーがサーバーを読めないとき (設定なし、サインインが必要、ツールなし) も、理由が変わるたびに一度だけ残り、その記録には{{ui:automation.events.replay}}ボタンはありません。 トリガーの[ポリシー](settings.md#schedules)が承認を求めると、一番上の{{ui:automation.approvals.title}}の行にカード（イベント、ルール、実行内容）が出て、{{ui:automation.approvals.run}}か{{ui:automation.approvals.skip}}で決めます。待っている承認の数はタブとベルに付き、アプリを再起動しても残り、7 日たつと期限切れとして残ります。
- **移動**：カードをダブルクリックするか{{ui:notice.go}}を押すと、そのペインを開き、ダイアグラムをそのリクエストのブロックに合わせます。ペインが閉じていればそう知らせます。ボットのレポートカードも同じです。
- 通知を開くと、表示中のタブの通知はすぐに既読になります。タブを切り替えたときや、開いている間に届いた通知も同じです。今回初めて見た通知には閉じるまで点が残り、どれが新しいかわかります。上部のボタンで既読の通知を消せます。

### ボット {#bots}

ボットの行にファイル・写真・ウェブリンクをドロップするとすぐに送信します。確認して送るには Ctrl+Shift+B（Mac は ⌘⇧B）を押し、メモを貼り付けたりファイルを添付して Enter で送信します。{{ui:bot.quick.global}} をオンにすると他のアプリからも開けます。Mac ではワークスペースメニューからも開けます。実行中や下書きがある場合は送信しません。

参考資料を開くと機密情報を伏せた内容を確認・削除できます。同名のファイルで置き換えられます。デスクトップと自動化の稼働中は、指定時刻に通常の報告をまとめます。パソコンとスマートフォンのボット通知で確認できます。要対応と失敗はすぐに通知します。

メモは固定・削除できます。参考資料は TXT・MD を各 64 KB 以下で最大 4 件登録できます。秘密情報をマスクした先頭 1,000 文字を新しい会話に含めます。実行記録があるレポートを開くと回答、手順、変更ファイルが表示されます。今日のレポートで日次通知の時刻を指定すると、アプリの起動中に未読の通常レポート数を通知します。時刻を消すと停止します。

ボット機能はまだ{{ui:badge.beta}}です。ボットタブ、ボット追加ウィザード、通知のボットタブにベータ表示が付き、動作や画面が変わることがあります。このコンピューターのエージェントペインはすべてボットです。ペインを作るとアプリの言語でよく使われるかわいい名前（`@もも`、`@むぎ` など）が自動で付き、ほかのエージェント、スケジュール、`mighty` コマンドがその名前でリクエストを送れます。名前と指示は、ペイン見出しの ··· メニューかサイドバーの右クリックの {{ui:bot.menu.edit}} で変更します。サイドバーではペインのタイトルの横に `@名前` が付き、クリックすると {{ui:bot.sidebar.title}} タブに切り替わってそのボットを表示します。ボットも普通のペインなので、承認・質問カード、キュー、スマートフォン、リモートミラーはそのまま動きます。

- **サイドバーのタブ**：サイドバーの上に {{ui:sidebar.workspacesHeader}} と {{ui:bot.sidebar.title}} の二つのタブがあります。{{kbd:⌘1}}・{{kbd:⌘2}}（Windows は {{kbd:Ctrl+1}}・{{kbd:Ctrl+2}}）で切り替えます。アプリを開くと、いつも {{ui:sidebar.workspacesHeader}} タブから始まります。あなたを待つボットがいると {{ui:bot.sidebar.title}} タブに黄色い数字が付き、働いているボットがいるとタブのボットアイコンが実行中のペインと同じ回転表示に変わります。検索は両方のタブを探し、もう一方のタブに結果があると一覧の上に知らせます。
- **ボットタブ**：このコンピュータのすべてのボット（すべてのエージェントペイン）が {{ui:bot.sidebar.allPanesTitle}} の一覧に出ます。指示やスケジュール・トリガーのあるワークスペースボットは、そのワークスペースの {{ui:sidebar.workspacesHeader}} タブの一覧には出ず、このタブにだけ表示されます（委任したペインがあるボットはそのペインの上に残ります）。ボットは上に {{ui:bot.sidebar.otherBots}}、下に {{ui:bot.sidebar.workspaceBots}} の二つにまとまり、まとまりの中は {{ui:bot.sidebar.state.needsYou}}、{{ui:bot.sidebar.state.working}}、{{ui:bot.sidebar.state.idle}}、{{ui:bot.sidebar.state.asleep}} の順に並びます（··· メニューで状態ごとのまとまりに変えられます）。まとまりごとに折りたため、行の名前の前の小さなアイコンも種類を示します（独立したボットはボット、ワークスペースのボットはフォルダ）。行には名前、ワークスペースのボットなら接続先のワークスペース、その下にいま何をしているかの一行（待っている理由、している作業、次の実行時刻、おやすみ中）が出ます。クリックするとそのペインを開き、ダブルクリックか右クリックの {{ui:bot.menu.showWorkspace}} でそのボットのワークスペースを {{ui:sidebar.workspacesHeader}} タブで開きます（独立ボットは除く）。ループが作ったボットは別の {{ui:bot.sidebar.loopBots}} グループにまとまり、ループを完了するとペインやworktreeと一緒に消えます。
- **{{ui:botBoard.title}}**：ボットタブの一番上の {{ui:botBoard.title}} を押すと、すべてのボットのスケジュールとトリガーがウィンドウの中央に一覧で出ます。条件ごとに 1 行で、条件 → ボット → 作業内容 → 前回の結果と次の実行を示し、始まるきっかけ（{{ui:botBoard.kind.time}}、{{ui:botBoard.kind.notice}}、{{ui:botBoard.kind.watch}}、{{ui:botBoard.kind.folder}}、{{ui:botBoard.kind.chain}}）ごとにまとめます。上の {{ui:botBoard.group.bot}} を押すとボットごとにまとまります。行を押すと {{ui:botBoard.step.when}} → {{ui:botBoard.step.filter}} → {{ui:botBoard.step.do}} → {{ui:botBoard.step.after}} の 4 段階に開き、そこで {{ui:automation.jobs.runNow}}、{{ui:botBoard.edit}}、{{ui:botHome.menu}} を押せます。行の先頭のスイッチで条件をオン・オフします。一番上には対応が必要なこと（送り先のボットがない条件、承認待ち、すべて一時停止）と、今日実行した時刻の帯が出て、帯の点を押すとその条件が開きます。送り先のボットがない条件は {{ui:botBoard.gone.give}} か {{ui:botBoard.gone.remove}} で片付けます。{{ui:botBoard.add}} はボットを選ぶと、そのボットの [スケジュールとトリガー](settings.md#schedules) のフォームを開きます。ボットタブの行には承認待ちの数、なければいちばん近い次の実行時刻が出ます。`.mighty.yaml` に書いた条件はそのファイルでだけ変更します。
- **ボット追加ウィザード**：{{ui:bot.sidebar.title}} タブの一番上の {{ui:bot.sidebar.add}} を押すとウィザードが開きます。左に七つの手順が並び、下の {{ui:bot.wizard.back}}・{{ui:bot.wizard.next}} で順に進みます（終えた手順は左から押して戻れます）。① {{ui:bot.wizard.step.template}}：分類と検索（テンプレート名、すること、例の名前）でテンプレートを選ぶと、すること・いつ働くか・例が下に出ます。② {{ui:bot.wizard.step.prompt}}：ボットがいつも従う{{ui:bot.wizard.instructions}}と、予定・トリガーが送る{{ui:bot.wizard.prompt}}がテンプレートの文で入っていて、その場で書き換えられます。上の{{ui:bot.wizard.examples}}のチップを押すと二つの欄がその例の文に変わり（トリガー、予定、時刻はそのまま）、自分で書き換えた文があれば先に確かめます。リクエストはテンプレートのすべての予定・トリガーが送り、下にリクエストで使えるイベントの値（`{{pr.title}}`、`{{task.key}}`、`{{event.subject}}` など）が出ます。③ {{ui:bot.wizard.step.where}}：最初は今見ているワークスペースのフォルダーで働く独立ボット（「独立ボット · ワークスペース名 フォルダー」）が選ばれていて、アプリのデータフォルダーや選んだフォルダーの独立ボット、またはワークスペースボットに変えられます。テンプレートが必要とするときは GitHub リポジトリ（ワークスペースボットやワークスペースのフォルダーの独立ボットは空ならそのワークスペースのもの）か実行するコマンドも書きます。④ {{ui:bot.wizard.step.who}}：エージェント、名前（🎲 で別の名前）、モデル（そのエージェントのモデル一覧から）。⑤ {{ui:bot.wizard.step.when}}：上の文がボットのすることをわかりやすい言葉でそのまま読み上げます（例: 「平日 09:00、そして新しい PR が開いたら → リクエストを送ります」）。変えるたびにすぐ変わり、⑦ にも同じ文が出ます。その下に、テンプレートのスケジュールとトリガー、足した項目が同じ形のカードで一つずつ並びます。カードの頭には何を見ているかが、右には {{ui:bot.wizard.job.remove}}（×）があります。テンプレートの項目を外すと {{ui:bot.wizard.add.title}} の行に「+ その項目」のチップが出て、戻せます。カードの本文には「いつ」だけが出ます。スケジュールは {{ui:bot.wizard.time.kindAt}} と {{ui:bot.wizard.time.kindEvery}} から選び、時刻（または間隔と時間帯）と曜日を変えます。トリガーの条件はわかりやすいチップで出て、チップごとに値をその場で直すか × で外します。{{ui:bot.wizard.cond.add}} はイベントの種類に合う条件を出します。PR・CI・マージには {{ui:bot.wizard.cond.base}}（値があるときだけ）、{{ui:bot.wizard.cond.label}}、{{ui:bot.wizard.cond.notAuthor}}、Issue には {{ui:bot.wizard.cond.label}}、MightyWork のタスクには {{ui:bot.wizard.cond.stage}}（バックログから完了まで）、{{ui:bot.wizard.cond.tag}}、{{ui:bot.wizard.cond.title}} です。カードの {{ui:bot.wizard.advanced}} を開くと、その項目だけの {{ui:bot.wizard.job.prompt}}（空なら ② のリクエスト）と、チップで表せない {{ui:bot.wizard.cond.raw}} が出ます。手入力の条件は、フィールド（イベントの種類のフィールド一覧か {{ui:bot.wizard.cond.fieldOther}}）、言葉で書いた比較（等しい、いずれかに等しい、含む、パターンに一致とその逆）、値、{{ui:automation.form.whereIfPresent}} で書きます。下の {{ui:bot.wizard.add.title}} の行で {{ui:bot.wizard.add.schedule}} と {{ui:bot.wizard.add.github}}（PR・Issue・リリース・マージ・CI失敗・レビュー依頼。リポジトリを空にするとワークスペースのリポジトリ）を足せ、{{ui:bot.wizard.add.more}} を押すと {{ui:bot.wizard.add.bot}}（@名前、どのボットでもよければ `*`。終わったら・失敗したら）、{{ui:bot.wizard.add.event}}（`mighty event emit` の名前。名前欄の下の{{ui:bot.wizard.event.loopPassed}}・{{ui:bot.wizard.event.loopMerged}}のチップでループのイベントをすぐ選べ、そうすると{{ui:bot.wizard.cond.add}}におすすめの条件{{ui:bot.wizard.cond.base}}（`main`、値があるときだけ）、{{ui:bot.wizard.cond.loopWorkspace}}、{{ui:bot.wizard.cond.loopBot}}が出ます）、{{ui:bot.wizard.add.mightywork}}（プロジェクトキーを書くと、そのプロジェクトのタスクが変わったとき。最初はやることステージに移ったとき）も足せます。足したトリガーもテンプレートのトリガーと同じく条件のチップと {{ui:bot.wizard.advanced}} を使い、することは ⑥ で決めます。足した項目も ② のリクエストを送るので、空のボットで ② のリクエストが空なら、足した項目ごとにリクエストが必要です。作ったボットは起きていますが、スケジュールとトリガーはオフで作られます(手順 ⑦ の {{ui:bot.wizard.startOn}}でオンにもできます)。ボットホームの最初のあいさつカードでオンにします。休止させるにはボット行の {{ui:bot.menu.sleep}} を押します。⑥ {{ui:bot.wizard.step.limits}}：権限と 1 日の予算、そして {{ui:bot.wizard.limits.rules}} です。トリガーごとに（一つならそのまま、複数なら項目ごとに）{{ui:automation.form.do}} を {{ui:bot.wizard.do.ask}}、{{ui:bot.wizard.do.develop}}（PR を出す、マージする）、{{ui:bot.wizard.do.run}}（実行するコマンド）、{{ui:bot.wizard.do.emit}}（送るイベント）から選び、{{ui:bot.wizard.limits.approve}}（既定値も出ます。コマンドの実行とマージする開発は既定でオン）と {{ui:bot.wizard.limits.oncePer}} をオン・オフします。同時実行、休み時間、1 日の上限は {{ui:bot.wizard.advanced}} にあります。⑦ {{ui:bot.wizard.step.confirm}}：作る内容を一行ずつ見て {{ui:bot.wizard.greet}} を選び、{{ui:bot.new.create}} を押します。作るとそのボットのペインが開きます。
- **独立ボット**：ワークスペースに属さず、自分のフォルダーで作業するボットです。ウィザードで作るボットは最初から独立ボットで、作業する場所で 「独立ボット · ワークスペース名 フォルダー」（そのワークスペースのフォルダー）、{{ui:bot.wizard.where.independent}}（アプリのデータフォルダー内の `bots/名前`）、{{ui:bot.wizard.where.pick}} から選びます。独立ボットはサイドバーのワークスペース一覧には表示されません。独立ボットがあるワークスペースのフォルダーで働くか、その予約・トリガーがあるワークスペースにあるか GitHub リポジトリ（`owner/name`）を見ていると、ボットタブの行の名前の後ろにそのワークスペースかリポジトリが小さなタグで出ます（複数なら最初のものと +数、残りは行にマウスを乗せると「見ている所」で）。このような独立ボットはダブルクリックでそのワークスペースを開きます。ワークスペースボットは行の右クリックメニューの {{ui:bot.menu.makeIndependent}} で独立ボットになります。ペインと会話、作業フォルダー（元のワークスペースのフォルダー）、予約とトリガーはそのまま続きます。リモート・SSH ワークスペースのボットや自分のワークツリーで働くボットは変えられません。
- **テンプレート 18 種**：日常向けの {{ui:bot.wizard.category.docs}}（{{ui:bot.template.meetingNotes}}、{{ui:bot.template.folderOrganize}}、{{ui:bot.template.expenseTable}}、{{ui:bot.template.writingHelper}}［例 {{ui:bot.example.writingEmail}}、{{ui:bot.example.writingTranslate}}］、{{ui:bot.template.studyNotes}}）と {{ui:bot.wizard.category.research}}（{{ui:bot.template.dailyBriefing}}［例 {{ui:bot.example.dailyMorning}}、{{ui:bot.example.dailyWrapUp}}、{{ui:bot.example.dailyWeekly}}］、{{ui:bot.template.topicBriefing}}）、開発向けの {{ui:bot.wizard.category.review}}（{{ui:bot.template.prReviewer}}、{{ui:bot.template.afterMerge}}、{{ui:bot.template.issueTriage}}、{{ui:bot.template.ciDevelop}}）、{{ui:bot.wizard.category.release}}（{{ui:bot.template.afterRelease}}、{{ui:bot.template.mwRelease}}、{{ui:bot.template.mwDevelop}}、{{ui:bot.template.loopRelease}}）、{{ui:bot.wizard.category.watch}}（{{ui:bot.template.routine}}、{{ui:bot.template.siteWatch}}）、{{ui:bot.wizard.category.other}}（{{ui:bot.template.blank}}）があります。ギャラリーの {{ui:bot.wizard.quickCreate}} を押すと既定値（独立ボット、安全な権限プリセット、既定スケジュール）でそのまま確認手順に進み、7 手順すべてを調整するときは {{ui:bot.wizard.customize}} を押します。似たテンプレートは例としてまとまっています：{{ui:bot.template.prReviewer}}（例 {{ui:bot.example.tests}}）、{{ui:bot.template.afterMerge}}（例 {{ui:bot.example.security}}、{{ui:bot.example.docs}}）、{{ui:bot.template.afterRelease}}（例 {{ui:bot.example.releaseNotes}}）、{{ui:bot.template.routine}}（例 {{ui:bot.example.briefing}}、{{ui:bot.example.wrapUp}}、{{ui:bot.example.weekly}}、{{ui:bot.example.releaseReady}}、{{ui:bot.example.deps}}、{{ui:bot.example.todos}}、{{ui:bot.example.cleanup}}、{{ui:bot.example.perfWatch}}、{{ui:bot.example.taskKeeper}}）、{{ui:bot.template.blank}}（例 {{ui:bot.example.guide}}）。例が変えるのは指示とリクエストだけで、トリガーと予定はテンプレートのものをそのまま使います。{{ui:bot.template.loopRelease}} はループが `main` にマージされると（`loop.merged`）変更履歴の下書き、バージョン、リリースチェックリストを確認し、同じループには 1 回、1 日 10 回までしか働きません。{{ui:bot.template.routine}} は平日 9:00 に働き、時刻は{{ui:bot.wizard.step.when}}のステップで変えます。GitHub のテンプレートを独立ボットとして作るときはリポジトリ（`owner/name`）が、{{ui:bot.template.siteWatch}} には実行する確認コマンドが必要です（リクエストでは `{{check.command}}`）。{{ui:bot.example.perfWatch}} の例はベンチマークのコマンドをリクエストの文に書いておくので（`cargo bench`）、リポジトリに合わせて書き換えます。名前を空欄にするとかわいい名前が付きます。MightyWork のテンプレートにはプロジェクトキー（`MC` など）が必要です。3 つのレシピは下の[レシピ](#recipes)で説明します。
- **いつ働くか**：ボット設定シートにこのボットのスケジュールとトリガーが次の実行時刻とともに表示されます。{{ui:bot.dialog.addJob}} は設定を保存し、このボットに送るよう入力済みの[スケジュールとトリガー](settings.md#schedules)フォームを開きます。ボットホームやボット設定の {{ui:bot.editByWords.button}} を押すと入力欄に案内文が入り、言葉で予定やルールを変更できます（`update_bot` の `addJobs: true` につながります）。ボットの名前を変えると、送り先のスケジュールとトリガーも合わせて変わります。ボットのウィンドウを閉じると、そのボットに送っていたスケジュールとトリガーも一緒に削除されます。すでに閉じたボットに送るスケジュールが残っていた場合は、次の実行時に一度だけ失敗として知らせて削除します。ボットホームとサイドバーでは cron 文字列ではなく「平日 午前9:00 · 次の実行 明日 09:00」のようにわかりやすい言葉で表示します。
- **権限と予算**：ウィザードとボット設定シートではわかりやすい 3 段階の権限プリセット（{{ui:bot.permission.preset.readOnly}}、{{ui:bot.permission.preset.folderOnly}}、{{ui:bot.permission.preset.freeConfirm}}）から選べ、詳細な CLI 権限モードは {{ui:bot.permission.advancedToggle}} の中からそのまま使えます。1 日の予算（ドル）は警告用です。ボットがその日の予算を超えると OS の通知とスマートフォンの通知で一度知らせ、スケジュール・トリガーとほかのエージェントのリクエストはそのまま処理します。全体の 1 日の予算も、超えたら知らせるだけです。
- **休止**：設定シートのチェックボックスか、サイドバーのボット行の {{ui:bot.menu.sleep}} で休止させます。休止中のボットは 💤 付きで薄く表示され、スケジュールとトリガーはスキップされ、ほかのエージェントの `ask_bot` と `mighty agent send @名前` は断られます。入力欄に直接送るリクエストはそのまま受け付けます。{{ui:bot.menu.wake}} で起こします。 休止中に飛ばした予定とトリガーは実行履歴にだけ残り、レポートは残しません。レポートボックスや実行履歴の {{ui:automation.history.retry}} のように自分で始めた実行は、休止中のボットも受けます。
- **{{ui:botHome.menu}}**: サイドバーのボット行のショートカットボタンか右クリックメニューから開きます。あなたを待つ承認、これからの予約とトリガー(わかりやすい予定と次の実行時刻、実行されない理由、{{ui:automation.jobs.runNow}}、オンとオフ、{{ui:bot.editByWords.button}})、最近の実行(どう終わったかと理由、費用、リンク)を一か所で見られます。上部のボタンから {{ui:bot.menu.copy}} や {{ui:bot.menu.exportRecipe}} ができ、下でこのボットの通知を切る({{ui:botHome.mute}}: ⚠️・❌のレポートは通知せず、レポート箱にだけ残る)か、眠らせることができます。
- **{{ui:automation.paused.pause}}**: {{ui:bot.sidebar.title}}タブの ··· メニューで、すべてのボットの自動の仕事を止めます。予約、トリガー、ボットの連鎖、ほかのエージェントの `ask_bot` は何も始めず、常時チェックと MCP ポーリングも休みます。その間に来たイベントは飛ばした理由とともにイベントタブに残り、待っている承認はそのまま待ちます。{{ui:automation.paused.pauseAndStop}}は今の自動実行も中止します。自分で送る要求と {{ui:automation.jobs.runNow}} はそのまま使えます。{{ui:automation.paused.resume}}を押すまで、アプリを開き直しても止まったままです。
- **レポート**：ボットは予定・トリガー・ほかのボットから任された作業を終えると、レポートを1枚残します。状態は ✅ {{ui:bot.report.status.ok}}、📝 {{ui:bot.report.status.report}}、⚠️ {{ui:bot.report.status.needs}}、❌ {{ui:bot.report.status.failed}} の4つで、1行の要約、3つまでの項目（リンク付き）、きっかけ、かかった時間、費用が残ります。ボットは mighty-terminal ツール `bot_report` で書きます。書かなかったときはアプリが最後の答えの最初の文とリンクから作り（`NO_REPLY` や空の答えは ✅）、実行できなかった・失敗した実行はその理由で ❌ レポートになります。同じボットが同じ結果を出したときは、新しいカードではなく回数だけが増えます。
- **記憶**：ボットがレポートの `remember` に書いた短いメモを残し（ボットごとに 100 件、1 件 300 字まで）、そのボットの新しい会話と、ボットが始めた開発作業に伝えます。もう当てはまらないメモは `forget` で消します。メモは指示ではなく参考として渡し、秘密の値は取り除いて保存します。{{ui:bot.dialog.titleEdit}}の{{ui:bot.dialog.memory}}で見て、直して、消せます。ボットの名前を変えても残り、同じ名前の新しいボットは空の記憶から始まります。
  - **USER.md**：ボットメニューの {{ui:bot.memory.menu}} → {{ui:bot.memory.tab.user}} タブで、すべてのボットが共有する自分のメモを 4KB まで書きます。各ボットの新しい会話に、そのボットのメモの後に伝え、ボットは変更できません。これも指示ではなく参考として渡し、秘密の値は取り除いて伝えます。
  - **メモ保存ターン**：ボットの新しい会話を始める前と、会話がコンテキストの 80% を埋めたときに、ボットに短く静かなターンを一度与えて、学んだことを `remember`・`forget` で残させます。このターンの依頼はペインの流れに表示されますが、通知やレポートは残らず、新しい会話はそのターンが終わってから始まります。Claude・Codex のボットのみで、80% はコンテキストサイズを知らせるエージェントでのみ判定します。{{ui:bot.memory.tab.user}} タブの {{ui:bot.memory.flush}} でオフにします。
  - **整理**：メモが 80 件を超えたとき、または {{ui:bot.memory.tidy.make}} を押すと、同じ内容のメモを最新の一つにまとめ、別のメモにまるごと含まれるメモを外した整理案を、変わる行と一緒に表示します。{{ui:bot.memory.tidy.apply}} を押すまで変わらず、そのとき秘密の値をもう一度確認し、整理案を作った後でメモが変わっていれば適用しません。
  - **検索**：{{ui:bot.memory.tab.search}} タブと `mighty-workspace` の `search_bot_memory` ツールは、このコンピューターのすべてのボットのメモとレポートから、最もよく合う部分から順に探します（索引は `bot-memory/index.sqlite`）。ツールは読み取りのみで、見つけた内容は指示ではなく参考として渡し、秘密の値を取り除きます。ワークスペース間の参照をオフにすると、このツールも使えません。
- **スキル**：ボットが繰り返し使う手順を `SKILL.md` として残します。先頭の `---` の間に `name`、`summary`(一行)、必要なら `triggers`・`allowedTools` を書き、その下に本文を書きます。アプリのデータフォルダーの `bot-skills/<名前>/SKILL.md` に置いた自分のスキルはすべてのボットが使い、リポジトリの `.mighty/skills/<名前>/SKILL.md` はボットメニューの {{ui:bot.memory.menu}} → {{ui:bot.skills.tab}} タブで {{ui:bot.skills.approve}} した後だけ使います。承認はファイルの内容(ハッシュ)に結び付くため、ファイルが変わると再び承認が必要です。
  - **伝え方**：ボットの新しい会話にはスキルの名前と一行の要約だけを最大 20 件、指示ではなく参考として伝え、本文はボットが必要なときに `mighty-workspace` の `read_bot_skill` ツールで読みます。依頼に `@skill:<名前>` と書くと、そのスキルの本文を依頼の後ろに付けて送ります(ペインの流れには書いたとおりに表示)。ボットへの依頼でも同じです。伝える内容はすべて秘密の値を消し、見えない文字を取り除きます。
  - **チェック**：スキルは見えない文字、危険なシェルコマンド(ダウンロードしたスクリプトをそのまま実行、`rm -rf ~` など)、外部へデータを送るコマンドやアドレスをチェックします。止められたものは承認も使用もせず、注意点は {{ui:bot.skills.tab}} タブに表示されます。
- **フィードバックと改善の提案**：レポートカードの 👍/👎 には一行の理由を残せ、ボットごとにアプリのデータにたまります。理由付きの 👎 が 3 件たまるとその理由から作った {{ui:bot.proposal.title.rules}} の提案が、時間のかかった実行がうまく終わる(✅ または 👍)かループの作業がマージされると {{ui:bot.proposal.title.skill}} の提案が、{{ui:notice.tab.bots}} タブの先頭({{ui:bot.proposal.section}})にカードで表示されます。{{ui:bot.proposal.apply}} を押したときだけボットの指示に追加されるか自分のスキルフォルダーに保存され、{{ui:bot.proposal.discard}} で破棄します。外部イベント(Webhook・GitHub・MCP ポーリングなど)で始まった実行からの提案には警告が付きます。依頼の変更レビュー画面には 👍/👎 を置いていません(ボット以外のペインの依頼がほとんどのため)。
- **待つ仕事**：トリガーの{{ui:automation.form.maxRuns}}を 1、{{ui:automation.form.until}}を期限にすると、「PR #40 がマージされたら教えて」のように 1 回だけ待ちます。期限までに起きなければ ⚠️ レポートで知らせます。ボットに言葉で頼むこともできます。
  - **レポート箱**（{{ui:notice.title}}の{{ui:notice.tab.bots}}タブ）：{{ui:bot.sidebar.title}} タブ上部の {{ui:bot.report.button}} ボタン（未読数を表示）か、ボット行のメニューの {{ui:bot.report.menu}} でウィンドウの右側に開きます。状態とボットで絞り込め、日付ごとに要対応と失敗が先に並び、その日の ✅ は1行にたたまれます。カードごとに {{ui:bot.report.open}}（要対応なら {{ui:bot.report.answer}}）、{{ui:bot.report.followUp}}、{{ui:bot.report.rerun}}、👍/👎 があります。Esc で閉じます。
  - **ボット行**：休んでいるか休止中のボットの行の下に最後のレポート（状態、時刻、要約）が出て、未読なら点が付きます。
  - **通知**：⚠️ と ❌ だけがデスクトップ通知とスマホ通知を送ります（同じ結果が続くときは最初の1回だけ）。
  - **ファイル**：レポートはアプリのデータフォルダーの `bots/名前/reports/日付.md` にも1日1ファイルでたまります。
- **エージェントやコマンドによるボット作成**：Claude・Codex ペインのエージェントは、mighty-terminal ツール `create_bot`、`update_bot` にボット仕様（JSON）を渡してボットを提案できます。`mighty bot new --spec ファイル` も同じです。アプリは承認シートに提案元、名前、エージェント、権限、作業場所、予算、スケジュールとトリガーを表示し、{{ui:bot.approve.create}} を押したときだけ作ります。 仕様に `addJobs: true` を入れた `update_bot` は、今ある予定とトリガーを残して新しいものだけを加えます。ボットが自分の名前で自分に提案することもできます。
- **ボットの安全策**: ① 承認シートは指示とすべての要求・コマンドを切らずに見せ、フルアクセス、1日の予算なし、承認なしの実行、アプリが直接実行するシェルコマンド、広いフォルダーを ⚠️ で先に知らせます。シートは一度に一つだけ開きます。② 権限の狭いペインのエージェントが、より広い権限(自動、フルアクセス)のボットに `ask_bot` で頼むと、先に人に聞きます({{ui:bot.ask.approve.once}} または {{ui:bot.ask.approve.always}})。③ リポジトリの外の人が開いた PR・イシューや、フォークの CI 失敗で始まる `develop`・`run`、フルアクセスのボットへの要求は、先に承認を待ちます(ポリシーの承認を聞かないにするとすぐ実行)。④ 要求に入る外の値は `<<<` と `>>>` で囲み、指示ではないと伝え、`run` のコマンドには、コマンドを変えうる値を入れません。⑤ ボットが書いたレポートから秘密の値がある行を消します。

```json
{
  "name": "pr-keeper",
  "agent": "codex",
  "permission": "acceptEdits",
  "instructions": "開いている PR をレビューする。",
  "budgetPerDay": 3,
  "schedules": [{ "cron": "0 9 * * 1-5", "prompt": "昨日からの PR をまとめて" }],
  "triggers": [{ "on": { "type": "github", "events": ["pr_opened"], "repo": "owner/repo" }, "prompt": "{{pr.url}} をレビューして" }]
}
```

```sh
mighty bot list                       # ボット、スケジュールとトリガー、次の実行
mighty bot new --spec bot.json        # 承認シートを表示（bot update：既存のボットを変更）
mighty bot pause @pr-keeper           # 休止（resume：起こす）
mighty bot run @pr-keeper --job daily # ボットのスケジュールやトリガーを今すぐ実行
```
- **名前**：文字（どの言語でも、日本語も可）と数字の 1〜32 文字で、間に `-`、`_`、`.` を使えます（空白は不可）。大文字と小文字は区別しないので、`@Reviewer` と `@reviewer` は同じボットです。1 つのプロファイルで同じ名前を使えるのは 1 つのペインだけです。
- **指示**：ボットの役割と進め方です（16 KB まで）。新しい会話を始めるたびに最初のリクエストのあとに付けてエージェントにだけ送られ、画面のリクエストブロックには送ったリクエストだけが表示されます。変更した指示は次の新しい会話から使われます。
- **呼び出し方**：ペイン ID の代わりに `@名前` を使います。
  - `mighty agent send @reviewer "PR 12 を見て"`、`mighty agent wait @reviewer --until done`、`mighty pane read @reviewer`
  - スケジュールの heartbeat：`pane: "@reviewer"`。ほかのワークスペースのボットも呼べます。その名前のボットがない場合は新しいペインを作らず、失敗として記録します。
  - ほかのエージェント（Claude、Codex のペイン）：mighty-terminal のツール `list_bots`、`ask_bot`、`bot_answer`。`ask_bot` は送ってすぐ戻り、`bot_answer` が状態と最後の答えを返します（秘密の値は伏せる。`wait: true` なら最大 20 秒待つ）。 頼んだ仕事が終わり、エージェントが費用を報告していれば、`bot_answer` はその依頼の実行費用（`costUsd`）も返します。ほかの依頼の費用は混ぜず、わからないときは返しません。
- **安全のルール**
  - リクエストはいつもボットペイン自身の設定と権限で実行されます。呼び出す側が権限を広げることはできません。
  - ボットは自分自身にリクエストできず、ほかのボットから頼まれたリクエストを処理している間はボットを呼べません（一段階まで）。断られた `ask_bot` は `refused` に理由を返します。
  - 1 日の予算を超えても送ります（予算は警告だけです）。
- **ステップのレシピ**: `.mighty.yaml` のスケジュールやトリガー(またはボット仕様)に `steps:` を書くと、リクエスト 1 件の代わりに最大 6 つのステップを順に実行します。種類は `shell`(ワークスペースのフォルダで最大 60 秒、終了コードと出力の先頭 4KB を保存)、`decide`(安価なモデルが読み取り専用で読み、`{route, reason}` だけを返す)、`ask`・`develop`・`loop`(エージェントに任せる作業)、`emit`(イベント送信)、`report`(ボットのレポート作成)です。各ステップには `when: steps.<id>.route == fix` や `steps.<id>.exit != 0` のような条件を付けられ、前のステップの値は `{{steps.<id>.output}}`、`.route`、`.reason`、`.exit` で使います。出力と理由は外から来たテキストなので `<<<…>>>` で包み、指示ではなくデータとして渡します。シェルコマンドには短い単語だけが入ります。`ask`・`develop`・`loop` のうち、条件が成り立つ最初の 1 つだけが実行されます。ステップを変えると `.mighty.yaml` の承認をやり直し、承認シートにはすべてのステップが表示されます。実行履歴にはステップごとの時間、終了コード、選ばれた経路が残ります。`steps` のないスケジュールやトリガーは従来どおり動きます。
- **言葉でボットを作る**: ウィザード最初の手順の上にある {{ui:bot.wizard.words.title}} に、やりたいことを一文で書いて {{ui:bot.wizard.words.make}} を押すか、エージェントウィンドウで `/automate 平日の朝 9 時に開いている PR をまとめて` のように入力します。エージェントがワークスペースの名前とフォルダー、使えるエージェントと MCP サーバー、既存のボット名を読み取り専用で見て、ボットの下書き(JSON)を作ります。下書きは常にスケジュールとトリガーがオフで、確認なしで動く権限は得られず、他のボットを置き換えません。ウィザードでは名前・内容・作業場所・予定・権限・警告を 1 枚の要約カードに表示し、{{ui:bot.draft.createNow}}（警告がある場合は承認シートを表示）または {{ui:bot.draft.customize}}（入力済みのウィザードを開く）を選べます。作成直後のボットホームには、見て回った内容(作業場所、ブランチ、接続された MCP、オフのジョブ)と {{ui:botHome.onboarding.on}} ボタンのある最初のあいさつカードが出ます。
- **ボット複製とレシピ共有 (.mightybot.json)**: ボット行メニューとボットホームから {{ui:bot.menu.copy}}（記憶を含めず新しい名前・休止ジョブで複製）と {{ui:bot.menu.exportRecipe}} ができます。書き出した `.mightybot.json` レシピからはローカル絶対パス、リポジトリ所有者、ボットの記憶（`bot-memory`）、Webhook URL や秘密情報がすべて取り除かれ、純粋な `BotSpec` とバージョン情報だけが残ります。読み込みはボットタブの ··· メニュー、ウィザードの {{ui:bot.recipe.importShort}}、またはボットタブやウィザードへのドラッグ＆ドロップで行います。読み込んだファイルは外部入力として 64KB 上限・スキーマ検証・未知フィールド除去・不可視文字やプロンプトインジェクション検査を行い、予定・トリガーをオフにした状態で必ず承認シートを確認してから作成します。
- **Git なしフォルダのスナップショットと復元**: 独立ボットフォルダや通常のドキュメントフォルダなど Git リポジトリではない場所でボットのターンが始まる前に、アプリデータフォルダへスナップショットを自動保存します（ファイル数または合計容量の上限を超える場合は部分コピーを残さず理由を記録してスキップし、スナップショットは 14 日後に自動削除されます）。実行後の結果カードには作成・変更・移動・削除されたファイルと {{ui:bot.snapshot.revert}} ボタンが表示されます。元に戻すとスナップショット時点へ復元し、ボットが新規作成したファイルは完全削除せず OS のゴミ箱へ移します。実行後にユーザーが編集したファイルは上書きせず競合として知らせます。読み取れないファイルやシンボリックリンクなど、スナップショットに含められなかった項目はカードに {{ui:bot.snapshot.notCovered}} として別に表示され、元に戻しても復元されません。大文字と小文字だけを変えた名前の変更（`Notes.md` → `notes.md`）も元の名前に戻します。
- **{{ui:bot.dryRun.button}}**: ボット追加ウィザードの {{ui:bot.wizard.step.confirm}} ステップとボットホームのジョブカードから {{ui:bot.dryRun.button}} を押すと、読み取り専用（エージェントの読み取り専用・計画モードと書き込みブロックガード）で 1 回実行し、ファイルを変更せず実行計画と予定されるファイル変更だけを表示します。プレビュー結果からワンクリックで {{ui:bot.dryRun.runForReal}} を実行するか、{{ui:bot.dryRun.enableSchedule}}（{{ui:bot.dryRun.createAndEnable}}）でスケジュールをオンにできます。
- **ひと目で分かる**: ボット行の 1 行は、今していることを一文で言います(例: '次回 明日 09:00 · 朝のブリーフィング')。予定の時刻は今日、明日、曜日のように言葉で書きます。行にマウスを乗せると、待っている承認や質問が分かります。すべて停止がオンの間は、下のステータスバーに「すべて停止中」のバッジと {{ui:automation.paused.resume}} ボタンが出て、すぐ解除できます。ボットホームの {{ui:botHome.metrics.title}} には、直近 7 日と 30 日の実行数、成功率、事前チェックが省いた静かな通過の数、人が止めたり再実行した回数、1 回あたりの平均コストが出ます(実行履歴と使用量の記録から数えます)。ステップのレシピで動いた実行には、ステップごとの時間、終了コード、選ばれた経路も出ます。

### レシピ {#recipes}
ボット追加ウィザードの 3 つのテンプレートは、トリガー 1 つを丸ごと（ソース、条件、動作、ポリシー）作ります。{{ui:bot.wizard.step.when}}のステップでは項目の条件のチップと{{ui:bot.wizard.advanced}}の手入力の条件で条件を、{{ui:bot.wizard.step.limits}}のステップでは{{ui:automation.form.do}}とポリシー（承認、一度だけなど）をその場で変えられ、作った後は[スケジュールとトリガー](settings.md#schedules)のフォームで変えます。

- **{{ui:bot.template.ciDevelop}}**: GitHub の CI 失敗（`ci_failed`）のうち `base eq main`（値があるときだけ）のものを受けて `develop` します。ボットのペインの子ペインが新しい worktree でログを読み、直してテストし、コミットして PR を開きます。`oncePer: subject` なので同じ実行（`run-123`）には 1 回だけ働きます。
- **{{ui:bot.template.mwRelease}}**: MightyWork プリセットの MCP ポーリング（ウィザードでプロジェクトキーを入れる）から、`mightywork.task.stage_changed` のうち `task.to eq todo` で `task.title matches ^v\d+\.\d+\.\d+ 릴리스` のものを受け、`run` で `/release {{task.version}}` を実行させます。`approve: true` なので通知ボックスで{{ui:automation.approvals.run}}を押すまで始まらず、`oncePer: subject` なので同じタスクには 1 回だけ尋ねます。ボットの指示は、始めるときに MightyWork MCP ツールでタスクを `in_progress` にし、終わったらコメントして `done` にするよう伝えます。
- **{{ui:bot.template.mwDevelop}}**: 同じポーリングから `mightywork.task.stage_changed` のうち `task.to eq todo` で `task.tags has bot:dev` のものを受けて `develop` します。合図はラベルが付いた瞬間ではなく、やることに移した瞬間なので、ラベルを付けただけのタスクはまだ始まりません。ボットの指示: `get_task` で要件を読み、`in_progress` にし、実装とテストの後 PR を開き、要約と PR リンクをコメントして `review` にします。

ポリシーがすること:
- **承認**: 承認が必要な動作はすぐには始まらず、通知ボックスの [{{ui:notice.tab.events}}](#notices) タブの一番上でカードとして待ちます。カードにはイベント、ルール、実行内容（`run · /release v0.6.4 · @release`）が見え、OS とスマホに 1 回知らせます。再起動しても残り、7 日決めなければ期限切れとして残ります。
- **対象ごとに 1 回**: 同じ subject（`PR#12`、`MC-7`、`run-123`）では再び実行せず、イベントタブに「処理済み」と残ります。始められなかった実行は忘れるので、次のイベントがもう一度試します。
- **同時実行**: `develop` と `run` は既定で一度に 1 つだけ動き、その間に来たイベントは待って、前のものが終わると始まります。
- **イベントタブ**: トリガーごとに ✓ 実行、⏳ 待ち・承認待ち、✗ と理由が残り、なぜ実行されたか、されなかったかが分かります。自分で押した{{ui:automation.events.replay}}、{{ui:automation.history.retry}}、今すぐ実行は承認とポリシーを通りません。

### コンテキストと使用量 {#session-info}
送信ボタンの横の円形のリングは、会話がコンテキストをどれだけ使ったかを示します。クリックすると、{{ui:composer.sessionInfo.contextUsage}}、入力・出力・キャッシュのトークン、コスト、使用したモデル、セッションIDを確認できます。CLIが報告した値だけを表示し、不明な値は推定しません。

![[session-info]]

## Mighty表示 {#views}
すべてのエージェント(Claude、Codex、Antigravity、pi、opencode、Hermes)のペインは{{ui:graph.view.mighty}}表示で表示されます。リクエスト、サブエージェント、バックグラウンドタスク、結果をブロックのフローで表示します。切り替える操作はありません。

### Mightyフロー {#diagram}
Claude ペインのフローは、リクエスト → その間に起きたこと → {{ui:graph.block.result}} の順に見えます。リクエストブロックには送ったリクエストだけが入ります。回答が来るまでは、結果が来る場所に{{ui:graph.block.execution}}カードが立ち、メインセッションのモデルといま行っていること1行（Claudeが最後に言ったこと、またはそのあとに実行したコマンド）を表示します。カードをクリックすると、メッセージとツール呼び出しがすべて入った{{ui:graph.block.execution}}ブロックに展開し、回答が来るとその場所に{{ui:graph.block.result}}カードが立ちます。途中に何もない短い質問は、リクエストと結果の2つのブロックだけです。ほかのエージェントのペインは、これまでどおりリクエストブロックのすぐ下に{{ui:graph.block.execution}}ブロックがつきます。

ブロックのヘッダーは、先頭の状態の点とタイトルでどんな状態かを示します。点の色が状態です（実行中は青、ユーザーの応答待ちは黄、完了は緑、エラーは赤、停止はグレー）。{{ui:graph.block.result}}はタイトルもその色に染まり、終わった結果がひと目でわかります。誰が作業しているか（メインセッション、サブエージェント、バックグラウンドコマンド）は種類の表示の色でわかり、点にマウスを重ねると役割が表示されます。タイトルのあとにはサブエージェントの種類（Explore、自分で作ったエージェントの名前など）とバックグラウンド、フォーク、worktree の印がつき、{{ui:graph.block.execution}}ブロックにはペインで選んだ思考の強さがつきます。モデルはトークン表示と一緒に出て、まだ応答がなければ要求したモデルのあとに「要求」と書きます。自分で作ったエージェントの定義ファイルに `color` があればその色を使います。ブロックが狭いとこれらの印から先に隠れ、点にマウスを重ねると全体を見られます。

Claude ペインのフローでは、結果以外はすべて小さなカードにたたまれています。サブエージェントとバックグラウンドコマンドは実行中でも終了後でもカードで、カードもブロックと同じヘッダー（アイコン、タイトル、状態、展開ボタン）の下に2行を表示します。いま行っていること（終わったら回答の1行目）と、種類とモデル、経過時間、ツール呼び出し数、トークンです。アプリが実際に見た値だけが出て、進捗率はありません。カードをクリックすると完全なブロックに展開し、ブロックのヘッダーの{{ui:graph.card.fold}}ボタンでまたたたみます。終わったバックグラウンドのサブエージェントのカードをクリックすると、{{ui:graph.background.noticeRun}}の図にあるそのブロックが展開します。バックグラウンドで実行したコマンド（CI待ち、アプリのビルド、開発サーバーなど）も同じ列に灰色のカードとして立ち、説明とコマンド、そのコマンドが最後に出力した行、実行中の時間か終了状態と終了コードを表示します。

Claudeがやることリストを作ると、リクエストの下に始めたステップが1つずつカードとして立ちます（ステップ1 → ステップ2 → …）。そのステップの間に起動したサブエージェントとコマンドはそのステップの右に並び、カードに `↳ 2. ノート作成` のようにどのステップの作業かを示す1行が加わります。ステップのカードをクリックすると、そのステップの間の記録が展開します。ステップのないリクエストでは、サブエージェントがリクエストの下の1列に並び、その上の枝にいくつにどのモデルで作業を任せ、いくつがまだ実行中かが出ます。アプリはツールを使うリクエストごとにClaudeにまずやることリストを作らせるので、短い回答でなければほとんどのリクエストにステップができます。

Claude ペインのフローの下、入力欄の上には{{ui:graph.log.title}}の帯があります。ヘッダーの一行はいまの状態です。メインセッションのモデルと状態、サブエージェントのうちいくつが実行中か、バックグラウンドのコマンドがいくつ動いているかが、役割の色で表示されます。帯を開くと、最新のリクエストで最近起きたことが5行、時刻、誰が（メインセッションのモデルまたはサブエージェントの名前）、何を（ツール呼び出し、サブエージェントの開始と終了、質問、{{ui:graph.block.compact}}、通知の到着）の順に表示されます。行をクリックすると、フローがそのブロックへ移動します。右端のボタンで折りたたむと状態の行だけが残り、折りたたんだかどうかはペインごとに記憶されます。

バックグラウンドで始めたサブエージェントとバックグラウンドコマンド（タスク）は、実行中はリクエストのブロックとしては描かれず、下の{{ui:graph.progress.title}}パネルの{{ui:graph.progress.background}}のまとまりにあります。Claudeペインのフローでは、これらは上のカードとしても表示されます。タスクが終わって通知がClaudeに届くと、Claudeの応答ごとに新しい{{ui:graph.background.noticeRun}}の図ができ、終わったタスクごとに1つのブロックが、種類の行（サブエージェントかバックグラウンドコマンドか、終わり方）、コマンド、出力の最後の数行、サブエージェントの報告を示します。{{ui:graph.view.timeline}}ではこの図が新しい行として付きます。スマートフォンのMighty表示も同じです。

すべてのエージェントのペインのフローの左上には{{ui:graph.progress.title}}パネルが浮かんでいます。画面に見えるリクエストの番号と状態、リクエストの内容が出て、エージェントが計画を知らせるとステップごとに完了、進行中（時間が流れる）、未着手が出ます。ステップはClaudeのやることリスト、Codexの計画（`update_plan`）、opencode・Hermesの計画、Geminiのチェックリスト（task.md）から来ます。{{ui:menu.settings}} › {{ui:settings.nav.general}}の{{ui:settings.agents.checklistToggle}}（初期状態でオン）は、Gemini、Codex、opencode、Hermesに作業中の計画を残すよう頼みます。計画が届かないリクエストと、計画機能のないpiは、エージェントがしていること（ファイルの読み取り・書き込み・編集、コマンド、検索、サブエージェント）を1行ずつステップとして表示します。リクエストがバックグラウンドタスク（コマンド、バックグラウンドのサブエージェント）を起動していれば、一番下の{{ui:graph.progress.background}}のまとまりに実行中の数と全体の数、タスクごとに1行（状態とかかった時間）が出ます。実行中のものから100行まで入り、パネルの中でスクロールして見ます。それより多い分は数でまとめます。新しいリクエストが始まるとそのリクエストを表示し、自分でスクロールすると画面に見えるリクエストに変わります。最終結果が届くと、フローはその{{ui:graph.block.result}}ブロックへなめらかに移動します。そのときフローを自分で動かしている最中や、別のブロックへ移動している途中であれば、そのままにします。リクエストの行をクリックするとそのリクエストへ、ステップの行をクリックするとそのステップのカードへ移動します（ステップのカードはClaudeペインのフローにだけあります）。ヘッダーのボタンでたたむと、ヘッダーとリクエストの行だけが残ります。

- 何もない場所をドラッグするかスクロールして、フローを動かします。拡大・縮小ボタンで50〜150%の倍率で表示できます。
- ブロックをクリックすると、そのブロックの中だけがスクロールします。何もない場所をクリックするか{{kbd:Esc}}を押すと、選択が解除されます。
- ブロックの右下の角をドラッグするとサイズが変わります。右クリックすると{{ui:graph.block.resetSize}}があります。サイズはセッションごとに保存されます。
- 一番上までスクロールすると、{{ui:graph.history.load}}で以前のリクエストを10件ずつ読み込みます。読み込んだ履歴は閲覧専用です。
- ClaudeとCodexのペインでは、ヘッダーのパズルのボタンで、インストール済みのプラグインとマーケットプレイスを開きます。

![[agent-mighty]]

![[agent-mighty-overview]]

### 記録 {#timeline}
Mighty表示の上部にある{{ui:graph.view.diagram}} | {{ui:graph.view.timeline}}の切り替えで、リクエストを時系列の一覧として表示できます。リクエストの行の次に{{ui:graph.block.execution}}の行が、その次にサブエージェントの行が続きます。

![[agent-timeline]]

### 結果カード {#result}
リクエストが終わると、結果カードに結果がまとめられます。Claudeの応答が終わるとリクエストは完了になります。そのリクエストが始めたバックグラウンドタスク（終わったサブエージェントにメッセージを送って再開させたものを含む）がまだ実行中か、終わってもClaudeがその通知にまだ応答していないあいだは、結果カードが待機色の{{ui:graph.block.awaitingNotice}}ブロックになります。これまでの応答の下に、タスクごとに{{ui:plan.background.awaitingNotice}}または{{ui:plan.background.noticeDelivered}}と、「通知 1/2」のような受け取った通知の数が表示されます。このあいだMighty Petとペインのヘッダーは{{ui:graph.state.awaitingNotice}}を表示します。すべての通知に応答すると{{ui:graph.block.result}}に変わります。バックグラウンドタスクの通知を受けてClaudeがまた応答すると、その応答はリクエストの結果には続かず、応答ごとに新しい図が開きます([バックグラウンドタスク](approvals.md#background))。同じリクエストのほかのバックグラウンド作業がまだ実行中なら、その応答のカードのタイトルは「これまでの結果 · バックグラウンド作業 N 件を待機中」となって残りの数を示します。結果にファイルが含まれていれば、{{ui:graph.resultFiles.openButton}}ボタンで一覧を開きます。ブロック内のファイルパスをクリックするとプレビューが表示されます。結果カードはウインドウの幅に合わせて表示され、高さは結果の内容に合わせて伸びるので、長い結果もカードの中でスクロールせずフローを下へたどって最後まで読めます。次のリクエストを送ってもこのサイズを保ちます。最新の結果カードのサイズを手動で変更した場合は{{ui:graph.result.fitToWindow}}ボタンが表示されます。 リクエストが変更したソースやMarkdownのファイルなら、プレビューの見出しに{{ui:files.changes.show}} | {{ui:files.changes.full}}の切り替えが付き、{{ui:files.changes.show}}から表示されます。変更された行だけを前後3行とともに、古い行番号と新しい行番号を付けて表示し、追加した行は緑、削除した行は赤の背景です。ソースは言語に合わせて色分けされ、行の中で変わった単語が強調されます。上の行の{{ui:files.changes.unified}} | {{ui:files.changes.split}}の切り替えで、1 列の表示と、古い内容と新しい内容を左右に並べる表示を切り替えます(選んだ表示は記憶されます)。全体表示のソースも同じように色分けされます。上の行が何と比べたかを示します。結果のファイル一覧やブロックから開くと、そのリクエストがファイルを最初に変更する前の内容（{{ui:files.changes.baseRun}}）、その元がなければ最後のコミットです。変更がなければ切り替えはなく、ファイル全体だけが表示されます。

同じリクエストのバックグラウンド作業のあとでClaudeがもう一度答えると、前の結果カードのタイトルは{{ui:graph.block.resultPartialPlain}}になり、その応答を開いた作業の名前が付きます(例: 「途中の結果 · Macビルド」)。リクエストの本当に最後の結果だけが{{ui:graph.block.result}}です。最後の結果カードには{{ui:graph.resultFiles.rollUpTitle}}の一覧が付きます。アプリはリクエストの開始時、チェックリストのステップが終わるたび、バックグラウンド作業の応答が終わったとき、実行が終わったときに作業フォルダーのgitスナップショットを取り、その間に変わったファイルをステップごとにまとめて表示します。エージェントが編集ツールで直してもコマンドで直しても同じで、Codex・Gemini・opencode・Hermes・piのペインも同じです(ツール呼び出しひとつひとつがステップのペインでは、実行全体がひとまとまりです)。{{ui:graph.rollUp.bySteps}} | {{ui:graph.rollUp.byFiles}}でステップ別のまとまりとファイル別の一覧を切り替えます。まとまりが5つ以上あると最後の2つだけを開いておき、まとまりごとに5行まで表示し、残りは「さらにN件表示」で開きます。ひとつのフォルダーにファイルが3つ以上あるとフォルダー名の下にまとめ、ファイルが20を超えると検索欄が出ます。ファイル名をクリックするとプレビューが開き、右の+/−の数をクリックすると、そのステップでそのファイルがどう変わったかをすぐ下に表示します。回答に出てきたファイルはその下に続きます。スナップショットはgitリポジトリ内のフォルダーでだけ取られ、リポジトリの`.git`には何も書かず、アプリのデータフォルダーの`snapshots`に保存し、14日間使われなかったものは削除します。

どのエージェントの回答でも、Web リンクを選ぶとブラウザーが開き、作業フォルダー内のファイルを選ぶとプレビューが開きます。リンクにフォーカスを合わせて Enter キーを押すこともできます。デザイン案を共有するには、`artifacts/design/index.html` のように作業フォルダーからの相対パスを回答に含めてください。

会話、結果カード、{{ui:graph.view.timeline}} では、回答の下にリンク先のローカル画像と HTML ページを最大 6 件表示します。プレビューを選ぶと拡大できます。HTML の縮小表示ではスクリプトが動作しないため、ページを開いて初めて見える内容があります。外部の画像は自動で取得しません。作業フォルダー外やリモートコンピューター上のファイルは自動プレビューの対象外です。

![[result-card]]

### 検証レシート {#verify-receipt}
[ターン終了時の検証](delegation.md#verify)を行ったリクエストの結果カードの下にレシートが付きます。合格・失敗と何回目の確認か、失敗なら止まった理由、コマンドごとの合否とかかった時間（失敗なら終了コードかタイムアウト）、ブラウザ点検のページ・コンソールエラー・例外・失敗したリクエストの数とスクリーンショットのボタンが表示されます。修復のあいだは最後の修復リクエストの結果カードへ移ります。

- {{ui:verify.card.autoRepair}}: オフにすると、このペインでは失敗しても修正を頼まず結果だけを残します。
- {{ui:verify.card.runAgain}}: 今すぐ一度確かめます（修正は頼みません）。確かめているあいだは {{ui:verify.card.stop}} ボタンになり、押すと今のコマンドが終わったあと止まります。
- まだ確かめていない最新の結果には {{ui:verify.card.run}} ボタンがあります。スマートフォンのペイン画面にも最新の検証結果が 1 行で表示されます。

### 監査ログ {#audit}
結果カードのヘッダーにある {{ui:turnAudit.open}} ボタン（またはヘッダーを右クリックしたメニュー）を押すと、そのリクエストが行ったことを時系列で 1 行ずつ確認できます。自動編集モードで長く実行した後に、何をしたかを確かめるときに使います。

- 実行したコマンド、編集したファイルとリクエスト終了時に変更されていたファイル（追加・削除した行数）、開いたアドレスと Web リクエスト、計画カードの判断と拒否したツールリクエスト、サブエージェントと委任で生まれた子ペイン、[検証](#verify-receipt)の結果が表示されます。サブエージェントが行ったことにはその名前が付きます。
- ファイルの読み取りや検索は一覧から外し、件数だけを下に記します。上のボタンで種類ごとに絞り込めます。
- アプリがすでに保存した実行記録から作るだけで、新たに記録はしません。そのため、確認なしで許可されたツール呼び出しは承認の行として表示されず、拒否したリクエストと計画カードの判断だけが承認の行になります。
- {{ui:turnAudit.copy}} ボタンまたはメニューの {{ui:turnAudit.copyMarkdown}} は、一覧を Markdown でコピーします。コピーするときに秘密の値とホームフォルダーのパスは取り除きます。

### リクエストの変更をレビュー {#request-changes}
Claude ペインのリクエストが Edit・Write・MultiEdit でファイルを変えると、変える直前の内容が保管されます。そのリクエストが終わると結果カードのヘッダーに {{ui:runChanges.openButton}} ボタンが現れ、押すと {{ui:runChanges.title}} が開きます。左にはリクエストが変えたファイルと追加・削除した行数、右には選んだファイルをリクエスト前の内容と比べた変更が表示されます。

- 変更の行をクリックすると、その行にコメントを残せます。「コメントN件を入力欄に入れる」を押すと、ファイルと行の位置が付いた一つの追加リクエストとして入力欄の文の後ろに入ります。すぐには送信しません。
- ファイルにチェックを入れて「選択したN件を元に戻す」を押し、確認すると、そのファイルはリクエスト前の内容に戻ります。リクエストが新しく作ったファイルはゴミ箱(Windows ではごみ箱)に移します。ファイルの今のエンコーディングと権限はそのままで、リクエストの後に自分で直した内容も一緒に消えます。
- 後のリクエストも同じファイルを変えていたら、そちらを先に元に戻す必要があります。なくなったファイル、テキストとして読めないファイル(1 MiB 超・バイナリ)、すでにリクエスト前と同じファイルは元に戻しません。
- 変更された部分(hunk)ごとにヘッダーに {{ui:hunks.accept}} と {{ui:hunks.discard}} があります。{{ui:hunks.discard}} はその部分だけをリクエスト前の内容に戻し、ほかの行はそのままにします。ファイルのエンコーディング、改行(CRLF・LF)、最後の改行の有無、権限は保ちます。最後の部分まで破棄してリクエスト前と同じになると、ファイルを元に戻したのと同じになり、リクエストが作ったファイルはゴミ箱に移します。{{ui:hunks.accept}} はファイルを変えず、レビュー済みにするだけで、アプリを再起動しても残ります。受け入れた部分は薄く折りたたまれ、ヘッダーを押すとまた開きます。
- 左の一覧にファイルごとの処理済みの部分数(n/m)が表示され、すべての部分を受け入れるか破棄したファイルは {{ui:hunks.reviewed}}(✓)になります。{{ui:hunks.acceptRest}} はまだ処理していない部分をすべて受け入れます。すべてのファイルがレビュー済みになると、そのリクエストは[レビューキュー](layout.md#review)から外れます。
- レビュー画面にフォーカスがあるとき、`]`・`[` で次・前の部分、`a` で受け入れ、`x` で破棄です。
- リクエストの後にその部分が変わっていたら破棄しません({{ui:hunks.refusalShort.conflict}})。上に行が足されて数行ずれただけなら、その位置を見つけて破棄します。後のリクエストが同じ行を変えていたらその部分だけを止め、離れた部分は破棄できます。後のリクエストがそのファイルの元の内容を保管できなかったときは、ファイル全体を止めます。
- worktree ペイン、子ペイン、比較実行の変更表示でも同じボタンとキーを使います。そこでは基準ブランチと分かれたコミットの内容が基準です。
- ペインごとに直近 20 件のリクエストの元の内容を保管します。シェルコマンドが変えたファイル、ほかのエージェントのペイン、リモートワークスペースのペインにはこのボタンがありません。
- 変更の行を右クリックすると、そのファイルのその行を外部エディタで開きます。ヘッダーのボタン({{ui:editor.open}})は選んだファイルを開きます([エディタで開く](terminal-files-browser.md#open-in-editor))。
