---
title: 画面構成
order: 2
section: layout
---
ウインドウは左のサイドバーと右の作業エリアに分かれています。作業エリアでは、ペインをタブとして重ねたり、左右・上下に分割して並べたりできます。

![[overview]]

## コードとジャービス {#jarvis}

> ジャービスモードは{{ui:badge.beta}}です。{{ui:jarvis.mode.assistant}}の切り替えボタンとジャービス画面の名前の横にベータ表示が付き、動作や画面が変わることがあります。

起動時は{{ui:jarvis.mode.code}}モードです。サイドバー上部の{{ui:jarvis.mode.assistant}}を選ぶか、{{kbd:⇧⌘J}}（Windowsは{{kbd:Ctrl+Shift+J}}）で切り替えます。サイドバーを閉じているときはステータスバーから切り替えられます。Macではフルスクリーンで開きます。{{ui:jarvis.mode.code}}か{{kbd:Esc}}で元のペインと下書きに戻ります。もともとフルスクリーンだった場合はそのままです。

- **{{ui:jarvis.mac}}**にCPU使用率、メモリ使用量の推定値、データボリュームの空き容量、稼働時間が表示されます。CPUは2回目の測定から表示されます。ダッシュボードを閉じるか最小化すると測定を休止します。**{{ui:jarvis.schedule}}**には有効なボットごとの次の予定を時刻順に3件まで表示します。
- **{{ui:jarvis.work}}**で状態を選ぶと絞り込み、同じ状態をもう一度選ぶと解除します。行を開いて作業を確認したり承認に回答したりできます。自動化の承認は通知ボックスで確認します。
- **{{ui:jarvis.ask.talk}}** または {{kbd:⇧⌘M}}（Windows は {{kbd:Ctrl+Shift+M}}）を一度押して質問します。約 1.5 秒間の無音でマイクを切り、認識した質問を送信します。一度読み上げた後は次に押すまで録音しません。{{kbd:Esc}} で録音や応答を中止できます。**{{ui:jarvis.ask.spoken}}** を押すと自動読み上げをオフにできます。回答の再生ボタンで聞き直せます。文字で質問するには {{kbd:Enter}} を押します。
- 時刻、バッテリー残量、次のボットの予定はエージェントなしで確認できます。再生情報に対応するローカル Mac ビルドで「今、再生中の曲や動画は？」「あとどれくらい？」と続けて聞けます。Mac が提供するタイトルと時間を使用します。画面や動画は読み取りません。
- Mac で一般的な質問をするには、**{{ui:jarvis.ask.target}}** を一度選択します。サンドボックスを使わないローカルワークスペースの対応する Codex・Claude ペインやボットが対象です。話し終わると認識した質問が選択したサービスに自動送信され、アカウントの使用量に加算される場合があります。質問と直近最大 4 組の一般的なやり取りだけをモデルに渡します。コードの会話、ツール、ファイルやボットの指示は引き継ぎません。選択先とミュート設定は保存されます。**{{ui:jarvis.ask.clear}}** でこの相手との会話を消去できます。
- コードの作業は **{{ui:jarvis.ask.delegate}}** を開き、**{{ui:jarvis.assistant.target}}** と権限を確認します。ここでは音声入力の内容を確認してから手動で送信します。下書き、添付、実行中の作業があれば元のペインを確認するか別のペインを選んでください。
- 音声再生が可能な環境では**{{ui:jarvis.briefing.listen}}**で時刻、作業数とシステムの測定値を聞けます。会話内容やファイル名は含みません。言語とエンジンは[音声入力](settings.md#voice)で設定できます。

### パソコン操作 {#computer-use}

**{{ui:jarvis.ask.delegate}}** でツールを使えるローカルの会話を選びます。Codex の **{{ui:permission.label.onRequest}}** や Claude の **{{ui:permission.label.claude.acceptEdits}}** が使えます。操作と対象を選び、文字や音声で依頼を入力して送信します。依頼と承認した結果は選んだエージェントに共有されます。

- **{{ui:jarvis.computer.web}}** に公開 HTTPS アドレスを入力し、「最近の変更点を出典付きでまとめて」と依頼します。ページごとに確認し、ログイン情報のない一時ブラウザで開きます。
- **{{ui:jarvis.computer.app}}** で電卓を選び、「開いて現在の表示を教えて」と依頼します。起動、読み取り、操作の前に確認します。アプリとカカオトークには Cua Driver が必要です。OS の権限はご自身で設定してください。
- **{{ui:jarvis.computer.chat}}** の正確なトーク名を入力し、「表示中の会話を要約して返信の下書きだけ作って」と依頼します。開くと既読になる場合があります。送信前に宛先と本文を別途確認します。特定や読み取りができない場合はご自身でトークを開いてください。送信結果が不明な場合はアプリで確認してください。

## サイドバー {#sidebar}
サイドバーには上から順に次のものがあります。
- {{ui:sidebar.searchPlaceholder}}: {{kbd:⌘K}}を押すと検索欄に直接移動します。
- {{ui:phone.dashboard.title}}: すべてのワークスペースのペインの状態を1か所で確認します。
- {{ui:review.sidebar}}: レビューする変更があるペインとリクエストをまとめて確認します([レビュー待ち](#review))。
- {{ui:sidebar.workspacesHeader}}の一覧: ワークスペースをクリックすると、そのワークスペースに切り替わります。横の矢印をクリックすると、ペインの一覧を展開したり折りたたんだりします。
- 下部: ヘルプボタン、画面テーマのボタン(ダーク/ライト)と設定ボタン。

ワークスペースの一覧を展開すると、最後の行に{{ui:workspace.addPane}}ボタンがあります。ペインの行を右クリックすると、{{ui:menu.rename}}、{{ui:menu.closePane}}の項目があります。

### サイドバーの幅を調整する {#sidebar-resize}
サイドバーと作業エリアの境界線をドラッグすると、サイドバーの幅が変わります({{ui:sidebar.resize}})。
- 境界線にポインタを合わせると、アクセントカラーに変わります。左右にドラッグして幅を合わせます。幅は決まった範囲の中でだけ変わり、アプリを開き直しても保たれます。
- 境界線をダブルクリックすると、既定の幅に戻ります。
- 境界線をTabキーで選んで{{kbd:←}} / {{kbd:→}}を押すと、10pxずつ狭く・広くなります。
- 境界線を左端までドラッグすると、サイドバーが折りたたまれます。再び展開すると、ドラッグする前の幅に戻ります。

### サイドバーを折りたたむ {#sidebar-collapse}
作業エリアを広く使いたいときは、サイドバーを折りたたみます。
1. 作業エリアのヘッダー左上にあるサイドバーボタンをクリックするか、{{kbd:⌃⌘S}}を押します。{{ui:phone.dashboard.title}}の画面と最初の画面にも、同じ位置にこのボタンがあります。メニューバーの「表示」メニューにも{{ui:sidebar.collapse}}の項目があります。
2. 再び展開するときも、同じボタンか{{kbd:⌃⌘S}}を使います({{ui:sidebar.expand}})。

折りたたんだ状態は、アプリを開き直しても保たれます。折りたたんだ状態で{{kbd:⌘K}}を押すと、サイドバーが展開されて検索欄に移動します。

![[sidebar-collapsed]]

## 作業状況 {#dashboard}
サイドバーの検索欄の下にある{{ui:phone.dashboard.title}}をクリックすると、すべてのワークスペースのペインを状態順にまとめて表示します。
- 上部の欄で、{{ui:phone.dashboard.stat.running}}、{{ui:phone.dashboard.stat.waiting}}、{{ui:phone.dashboard.stat.done}}の件数を確認します。
- {{ui:dashboard.usage.title}}カードでアカウントの使用量を確認します。同じアカウントを使うほかのアプリやセッションと共有する上限です。
- ワークスペースごとに{{ui:files.pane.title}}ボタンと{{ui:workspace.addPane}}メニューがあります。
- カードをクリックすると、そのペインに移動します。ワークスペースかペインを選ぶと、作業状況から抜けます。

![[dashboard]]

## レビュー待ち {#review}
レビューするものを一か所にまとめて見ます。サイドバーの{{ui:phone.dashboard.title}}の下にある{{ui:review.sidebar}}を押すか、{{kbd:⇧⌘R}}(Windows: {{kbd:Ctrl+Shift+R}})を押すと{{ui:review.open}}パネルが開きます。項目の横の数字は待っている件数です。
- 表示されるもの: 変更を残して終わった[worktreeペイン](delegation.md#pane-worktree)と[子ペイン](delegation.md#states)、そしてペインごとに最後に終わったリクエストのうち変更したファイルが保管されたもの([リクエストの変更をレビュー](agent-pane.md#request-changes))です。まだ作業中のペインは終わるまで表示されません。 すべてのファイルをこの方法でレビューしたリクエストは外れます。
- 各行にペインの名前、エージェント、種類、ワークスペース、ブランチとベースブランチ、変更したファイル数と追加・削除した行数、状態({{ui:review.status.ready}}、{{ui:review.status.conflict}}、{{ui:review.status.merged}})が表示されます。競合が一番上、マージ済みが一番下です。
- ボタン: {{ui:review.action.changes}}、{{ui:review.action.merge}}(コミットしていないファイルがあるworktreeペインは{{ui:review.action.commitMerge}})、{{ui:editor.open}}、{{ui:review.action.pr}}(worktreeペイン)、{{ui:review.action.discard}}、{{ui:review.action.focus}}、{{ui:review.action.dismiss}}。マージ・破棄・PRはペインのバーや子のカードと同じ操作なので、同じ確認を経ます。リクエストの{{ui:review.action.changes}}はリクエストの変更レビューを開きます。
- {{ui:review.action.dismiss}}を押すと、その項目は作業が再び変わるまで隠れます。
- 一覧は実行が終わったとき、パネルを開いたとき、{{ui:review.refresh}}を押したときにgitを読み直します。描画のたびには読みません。
- worktreeペインと子ペインの行には、マージ前チェックの要約({{ui:review.checks.ok}}または警告の数)が付きます。押すとそのペインの{{ui:git.checks.tab}}タブが開きます([チェック](#checks))。要約は最後に読んだチェックとアプリがすでに知っていること(未コミットのファイル、残りのやること、ペインのPR状態)から作り、この一覧のためにghを呼ぶことはありません。

## コミット・PR {#git}
ワークスペースのgit作業を一つのパネルで行います。サイドバーのワークスペースメニューの{{ui:git.workbench.open}}、ワークスペースのヘッダーのブランチ表示、入力欄の`/git`で開きます。worktreeペインから開くと、そのペインのworktreeで作業します。
- {{ui:git.checks.changesTab}}タブ: 変更したファイルとdiff、ファイル・ハンク単位のステージング、ブランチの切り替え、コミットメッセージの下書き、コミット、push、PRの作成、失敗したCIの修正依頼があります。デフォルトブランチからはPRを作りません。
- {{ui:git.checks.tab}}タブ: マージ前に確認することを一つの画面にまとめます([チェック](#checks))。

### チェック {#checks}
worktreeペイン(ほかのペインは現在のブランチ)について五つを表示します。
- {{ui:git.checks.git.title}}: 未コミットの変更の数と、ベースブランチより進んでいる(↑)・遅れている(↓)コミットの数。
- {{ui:git.checks.pr.title}}: PR(GitLabはMR)の番号、状態、ドラフトかどうか、競合、レビュー結果(承認、変更リクエスト)。
- {{ui:git.checks.ci.title}}: チェックごとの結果。失敗したチェックがあれば{{ui:git.pr.fixChecks}}ボタンで失敗ログと一緒にエージェントに任せます。
- {{ui:git.checks.threads.title}}: 未解決のレビュースレッドのファイルと行、作成者、最初のコメント、返信数、リンク。
- {{ui:git.checks.checklist.title}}: そのペインの最後のリクエストのチェックリストで終わっていない項目。

- タブを開いたときと、開いている間は30秒ごとに読み直します。閉じている間は読みません。
- 項目ごとに読むので、gh・glabがない、ログインしていない、PRがない場合はその項目だけ{{ui:git.checks.unknown}}と表示されます。
- スレッドを選んで{{ui:git.checks.threads.toComposer}}ボタンを押すと、「PR #42 のレビューコメントを反映してください。」の下に`ファイル:行 (作成者): コメント`の一覧がそのペインの入力欄に入ります。すぐには送信しません。秘密情報に見える行は隠し、リンクのアカウント情報は取り除き、2,000文字までしか入れません。
- マージ前の確認: 失敗または実行中のチェック、未解決のスレッド、残りのやること、未コミットの変更(コミットしてマージは除く)、ドラフト、競合、変更リクエストのどれかがあると、worktreeバー、子のカード、レビュー待ちのマージボタンが理由を示してもう一度確認します。{{ui:git.checks.merge.confirm}}を押すとそのままマージします。止めはしません。

## ペインを追加する {#add-pane}
ペインは、AIエージェント(Claude、Codex、Antigravity、pi、opencode、Hermes)、ターミナル、ファイルのいずれかです。

1. サイドバーの{{ui:workspace.addPane}}ボタンをクリックします。
2. 作成するペインを選びます: エージェント(Claude、Codex、Antigravity、pi、opencode、Hermes)のペイン、{{ui:workspace.newTerminal}}、または{{ui:menu.showFiles}}({{kbd:⇧⌘E}})。メニューの一番下のまとまりには、ワークスペースを追加する3つの方法、{{ui:workspace.add.existing}}、{{ui:workspace.add.newFolder}}、{{ui:workspace.add.fromGit}}があります([ワークスペースを開く](getting-started.md#open-workspace))。
3. 新しいAIペインは、同じエージェントで最後に使ったペインのモデル、思考レベル、権限、表示方法を引き継ぎます。会話は新しく始まります。

ショートカット: {{ui:menu.newClaudePane}}は{{kbd:⌘N}}、{{ui:menu.addTerminalPane}}は{{kbd:⌘T}}、{{ui:menu.showFiles}}は{{kbd:⇧⌘E}}です。実行ペインは、すべてのワークスペースを合わせて128個まで開けます(ほかのコンピュータのペインをそのまま表示するリモートペインは数えません)。

> [!note]
> Claude以外のエージェント(Codex、Antigravity、pi、opencode、Hermes)のペインには{{ui:badge.beta}}の表示が付きます。

### 以前のセッションを続ける {#resume}
エージェントのペインを追加するとき、このフォルダに以前のセッションがあると選択画面が表示されます。Antigravityはこのフォルダの会話が表示され、サブエージェントが実行した会話は表示されません。
1. 新しい会話なら{{ui:resume.choice.startNew}}、以前の会話なら{{ui:resume.choice.resume}}ボタンをクリックします。
2. {{ui:resume.title}}の一覧からセッションを選びます。{{ui:resume.search}}で探すこともできます。
3. 新しいペインがそのセッションの続きから始まります。

![[resume-choice]]

![[resume-list]]

### 過去の会話を検索 {#conversation-search}
{{ui:conversationSearch.open}}（{{kbd:⇧⌘F}}）は、このフォルダの過去のセッションのリクエストと回答から言葉を探します。ワークスペースのヘッダーの虫めがねボタン、サイドバーでワークスペースを右クリックしたメニュー、メニューバーのワークスペースメニューからも開けます。
- 一つのメッセージにすべての単語が含まれるセッションが新しい順に最大50件表示され、見つかった言葉に印が付きます。ツールの出力は検索しません。
- Claude、Codex、Antigravity、piのセッションを検索し、opencodeとHermesのセッションは検索しません。ペインで開いているセッションと60日より古いセッションは含まれません。
- {{kbd:↑}} {{kbd:↓}}で選んで{{kbd:Enter}}を押すか、{{ui:conversationSearch.resume}}をクリックすると、新しいペインがそのセッションを続けます。
- {{ui:conversationSearch.export}}は、その会話のリクエストと回答をMarkdownファイルに保存します。
- リモートワークスペースでは使えません。セッションの記録がそのコンピュータにあるためです。

## タブと分割 {#tabs-splits}
- タブをドラッグしてほかのグループの中央にドロップすると、タブとしてまとまります({{ui:layout.drop.merge}})。
- グループの左・右・上・下の端にドロップすると、その方向に分割されます。
- 分割の境界線をドラッグするとサイズが変わり、ダブルクリックすると半分ずつに分かれます。
- ドラッグ中に{{kbd:Esc}}を押すとキャンセルされます。
- タブをダブルクリックすると名前を変更します。右クリックすると、{{ui:menu.rename}}、{{ui:menu.focusPane}}、{{ui:menu.closeTab}}の項目があります。

配置はワークスペースごとに保存されます。ワークスペースを切り替えても、それぞれの配置がそのまま残ります。

### ペインのメニュー {#pane-menu}
ペインのヘッダーにある…ボタンには、次の項目があります。
- {{ui:menu.rename}}
- {{ui:menu.focusPane}}: このペインだけを大きく表示します。もう一度選ぶと{{ui:pane.menu.restoreLayout}}で元に戻ります。
- {{ui:pane.menu.copyLog}}: エージェントペインの実行記録をコピーします。ターミナルペインでは、この位置に{{ui:pane.menu.terminalHistory}}があります([ターミナルペイン](terminal-files-browser.md#terminal))。
- {{ui:pane.menu.newConversation}}: 次のリクエストからは以前の会話を引き継ぎません(エージェントペイン)。
- {{ui:menu.closePane}}

ペインのヘッダーを右クリックすると{{ui:menu.rename}}、{{ui:session.menu.focus}}、{{ui:session.menu.close}}の項目があり、ターミナルペインには{{ui:terminal.history.title}}もあります。

## ショートカット {#shortcuts}
| ショートカット | 動作 |
|---|---|
| {{kbd:⌘O}} | {{ui:menu.openProject}} |
| {{kbd:⌘N}} | {{ui:menu.newClaudePane}} |
| {{kbd:⌘T}} | {{ui:menu.addTerminalPane}} |
| {{kbd:⇧⌘E}} | {{ui:menu.showFiles}} |
| {{kbd:⇧⌘F}} | {{ui:conversationSearch.open}} |
| {{kbd:⇧⌘R}} | {{ui:review.open}} |
| {{kbd:⇧⌘U}} | {{ui:attention.next}} |
| {{kbd:⌘K}} | {{ui:menu.searchWorkspaces}} |
| {{kbd:⌃⌘S}} | {{ui:sidebar.collapse}} / {{ui:sidebar.expand}} |
| {{kbd:⌘,}} | {{ui:menu.settings}} |
| {{kbd:Enter}} | リクエストを送信。実行中のペインでは{{ui:composer.busySend.title}}に従ってキューに入れるか、選んだエージェントの新しいworktreeですぐ実行([実行中に続けてリクエストする](agent-pane.md#queue)) |
| {{kbd:⇧Enter}} | 改行 |
| {{kbd:⌘Enter}} | 実行中のペインで、新しいworktreeですぐ実行([Mightyオーケストレーション](delegation.md#worktree)がオンで、gitリポジトリにあるペイン)。それ以外の実行中のペインではキューに追加 |
| {{kbd:Esc}} | シートを閉じる、スラッシュコマンドの一覧を閉じる |
| {{kbd:⌘=}} / {{kbd:⌘-}} / {{kbd:⌘0}} | {{ui:menu.textBigger}} / {{ui:menu.textSmaller}} / {{ui:menu.textActualSize}} |
| {{kbd:⌘?}} | {{ui:menu.help}} |
