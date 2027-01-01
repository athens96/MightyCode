---
title: 画面構成
order: 2
section: layout
---
ウインドウは左のサイドバーと右の作業エリアに分かれています。作業エリアでは、ペインをタブとして重ねたり、左右・上下に分割して並べたりできます。

![[overview]]

## パソコン操作 {#computer-use}

ローカルの Codex または Claude のチャットで、入力欄の下にあるモニターアイコン **{{ui:jarvis.computer.title}}** を押します。幅が狭いときはアイコンだけが表示されます。Codex の **{{ui:permission.label.onRequest}}** や Claude の **{{ui:permission.label.claude.acceptEdits}}** など、ツールを使えるモードを選びます。実行中の作業や承認待ちの操作があれば、先に完了してください。

対象を選び、文字または音声で依頼を入力してから手動で送信します。ツールの呼び出しを許可した後も、ページを開く前やアプリを操作する前に対象と操作を確認します。結果はこのチャットのエージェントに渡されます。名前のあるチャットからも直接依頼できます。予約、ループ、リモート、委任による実行では利用できません。

- **{{ui:jarvis.computer.web}}** に公開 HTTPS アドレスを入力し、「最近の変更点を出典付きでまとめて」と依頼します。ページごとに確認し、ログイン情報のない一時ブラウザで開きます。
- **{{ui:computerUse.chat.test}}** に [開発サーバーの URL](#web-test) を入力し、「検索欄に『ソウル』と入力して検索ボタンを押すと『検索結果』が表示されるか確認して」のように、操作と期待する結果を伝えます。
- **{{ui:jarvis.computer.app}}** で電卓を選び、「開いて現在の表示を教えて」と依頼します。起動、読み取り、操作の前に確認します。アプリとカカオトークには Cua Driver が必要です。OS の権限はご自身で設定してください。
- **{{ui:jarvis.computer.chat}}** の正確なトーク名を入力し、「表示中の会話を要約して返信の下書きだけ作って」と依頼します。開くと既読になる場合があります。送信前に宛先と本文を別途確認します。特定や読み取りができない場合はご自身でトークを開いてください。送信結果が不明な場合はアプリで確認してください。

### 開発サーバーでウェブアプリをテストする {#web-test}

1. デスクトップアプリで、このワークスペースの [実行アクションまたは割り当てられたポート](delegation.md#mighty-yaml) を使って開発サーバーを起動します。
2. ローカルの Codex または Claude のチャットで **{{ui:jarvis.computer.title}} → {{ui:computerUse.chat.test}}** を選びます。検出された URL を確認するか、`http://localhost:41000/search` のように入力します。`localhost`、`127.0.0.1`、`[::1]` の HTTP または HTTPS の URL を使います。認証情報やトークンは含めないでください。
3. 足りないツールがあれば **{{ui:settings.settingsWindowTitle}} → {{ui:settings.components.sectionTitle}}** を開き、[インストールします](settings.md#computer-use)。設定を閉じると準備状況が再確認されます。インストールが後で完了した場合は **{{ui:guidedPanel.recheckButton}}** を押してください。
4. テスト内容を手動で送信し、URL と手順を確認します。Playwright が一時プロファイルのブラウザでページの読み取り、入力、クリック、表示テキストの確認を行います。1 回に最大 12 ステップを実行し、最初の失敗で停止します。別のオリジンへの移動とパスワード入力はできません。

## サイドバー {#sidebar}
サイドバーには上から順に次のものがあります。
- {{ui:sidebar.searchPlaceholder}}: {{kbd:⌘K}}を押すと検索欄に直接移動します。
- {{ui:phone.dashboard.title}}: すべてのワークスペースのペインの状態を1か所で確認します。
- {{ui:sidebar.now.title}}: 確認が必要な作業と進行中の作業を5件まで表示します。現在のステップと経過時間は随時更新され、行をクリックするとそのペインに移動します。ボットの実行承認と確認する結果はそれぞれ1行にまとめられ、クリックするとその一覧が開きます。見出しをクリックすると件数だけを残して折りたたまれ、アプリを開き直してもそのまま保たれます。表示する作業がないときは表示されません。
- {{ui:review.sidebar}}で、回答待ちのリクエストとレビュー対象の変更を分けて確認できます（[レビュー待ち](#review)）。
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

## ワークスペースのヘッダーのボタン {#header-tools}
作業領域の右上には、よく使う {{ui:menu.showFiles}}、{{ui:conversationSearch.open}}、ペイン配置のボタンと {{ui:header.tools}} メニューがあります。{{ui:header.tools}} メニューには、残りの機能が名前と説明つきで 2 つのグループに並びます。
- プロジェクト: {{ui:git.workbench.open}}、{{ui:projectTasks.open}}、{{ui:workMap.open}}、{{ui:integrations.menu.browse}}
- エージェント: {{ui:agentContext.open}}、{{ui:sharedMemory.open}}
- サイドバーでワークスペースを右クリックしたメニューにも同じ順で並びます。別のコンピュータのワークスペースでは、そこで使えるものだけが表示されます。

## 作業状況 {#dashboard}
サイドバーの検索欄の下にある{{ui:phone.dashboard.title}}をクリックすると、すべてのワークスペースのペインとループを、現在の状態ごとにまとめて表示します。名前の下の行には、すべてのワークスペースのペイン数と、現在作業中のペインとループの数が常に表示されます。右の数字は、回答待ちのリクエストとエラーのペインです。
- {{ui:dashboard.state.check}}: 質問や権限リクエストへの回答を待っているペイン、今日失敗してからまだ開いていないエージェントのペイン、一時停止中のループです。上部の数字には、ボットの実行承認と確認する結果も含まれます。失敗したエージェントのペインは、開くと{{ui:dashboard.state.ended}}に移ります。
- {{ui:dashboard.state.running}}: 行ごとに、現在のステップ、完了したステップ数、経過時間が表示されます。ステップのある行をクリックするとすべてのステップが展開され、ステップのない行をクリックするとそのペインが開きます。{{ui:dashboard.row.stop}}はその実行だけを停止します。ループは[ループの画面](loops.md#control)で停止します。
- {{ui:dashboard.state.ended}}: 今日実行が終わったペインと、最後の回答の最初の一文です。
- {{ui:dashboard.state.rest}}: 今日はまだ作業していないエージェントのペインと、実行中でないターミナルのペインです。コマンドが失敗したターミナルのペインもここにあります。折りたたまれており、見出しをクリックすると展開します。接続が切れたパソコンのペインもここにあります。

上部の数字をクリックするとその状態だけが表示され、もう一度クリックするとすべて表示されます。右上で{{ui:dashboard.by.workspace}}を選ぶと、ワークスペースごとにすべてのペインを表示します。選んだ方法は次回も保たれます。この表示では、ワークスペースごとに{{ui:files.pane.title}}ボタンと{{ui:workspace.addPane}}メニューがあります。

- {{ui:dashboard.by.map}}で親ペインやループを選ぶと、同じワークスペース内で委任された子ペインが表示されます。ループの合間にも子が作業できるため、ループ数と作業中のエージェント数は異なることがあります。ペインを選ぶと担当者と最新の状態を確認して移動できます。
- {{ui:dashboard.by.time}}で同じグループの経過時間と承認・回答待ちの時間を比較できます。区間を選ぶと時刻と所要時間が表示されます。時刻の記録がない区間は表示されません。
- {{ui:dashboard.by.all}}でこのコンピュータとリモートの各ペインの最新作業とループを状態で絞り込みます。オフラインのペインは開けません。失敗したローカルの依頼の原文があり下書きが空なら、{{ui:dashboard.edit}}で内容を確認して自分で送信します。

- 質問や権限リクエストのある行を展開すると先頭のリクエストに回答できます。このパソコンまたは別の端末で回答した後、同じ行をもう一度展開すると次のリクエストを確認できます。読んでも回答するまで残ります。横の矢印で元のウインドウを開きます。
- ボットの実行承認と確認待ちの結果は別々に表示されます。選択すると、承認の一覧または[レビュー待ち](#review)を開きます。
- ミラーリング中のパソコンとの接続が切れると、そのパソコンのリクエスト数は再接続まで確認中と表示されます。このパソコンのリクエストには引き続き回答できます。
- {{ui:dashboard.usage.title}}カードでアカウントの使用量を確認します。同じアカウントを使うほかのアプリやセッションと共有する上限です。

![[dashboard]]

## アカウントの使用量 {#account-usage}
ウィンドウ下のステータスバーに、エージェントごとのセッション(5時間)と週間の上限の使用率が表示されます。クリックすると、すべての上限とリセット時刻を確認できます。
- 5分ごとに再確認します。ウィンドウが隠れている間は15分ごとです。上限がリセットされた直後と、実行の開始後・終了後にも確認します。すぐに確認するには、横の更新ボタンを押します。
- かっこ内の予想は、これまでの平均ペースで使い続けた場合のリセット時の使用量です。100%を超える場合は、リセット前に上限に達することを意味し、クリックするとおおよその時刻がわかります。上限の期間が始まったばかりのときや、確認した値が古いときは表示されません。
- リセット時刻を過ぎて、まだ新しい値を確認できていないときは {{ui:windows.accountUsage.chipEmpty}} と表示されます。
- Claude は、{{ui:windows.accountUsage.toggleLabel}}をオンにした場合だけアプリが自動で確認します。オフの間は、Claude の実行中にだけ値が変わります。

## レビュー待ち {#review}
レビューするものを一か所にまとめて見ます。サイドバーの{{ui:phone.dashboard.title}}の下にある{{ui:review.sidebar}}を押すか、{{kbd:⇧⌘R}}(Windows: {{kbd:Ctrl+Shift+R}})を押すと{{ui:review.open}}パネルが開きます。吹き出しの横は回答待ちのリクエスト数、クリップボードの横は確認待ちの結果数です。パネル上部で質問や権限リクエストに回答できます。
- レビュー対象は、変更を残して終わった[worktreeペイン](delegation.md#pane-worktree)と[子ペイン](delegation.md#states)、そしてペインごとに最後に終わったリクエストのうち変更したファイルが保管されたもの([リクエストの変更をレビュー](agent-pane.md#request-changes))です。まだ作業中のペインは終わるまで表示されません。 すべてのファイルをこの方法でレビューしたリクエストは外れます。
- 各行にペインの名前、エージェント、種類、ワークスペース、ブランチとベースブランチ、変更したファイル数と追加・削除した行数、状態({{ui:review.status.ready}}、{{ui:review.status.conflict}}、{{ui:review.status.merged}})が表示されます。競合が一番上、マージ済みが一番下です。
- ボタン: {{ui:review.action.changes}}、{{ui:review.action.merge}}(コミットしていないファイルがあるworktreeペインは{{ui:review.action.commitMerge}})、{{ui:editor.open}}、{{ui:review.action.pr}}(worktreeペイン)、{{ui:review.action.discard}}、{{ui:review.action.focus}}、{{ui:review.action.dismiss}}。マージ・破棄・PRはペインのバーや子のカードと同じ操作なので、同じ確認を経ます。リクエストの{{ui:review.action.changes}}はリクエストの変更レビューを開きます。
- {{ui:review.action.dismiss}}を押すと、その項目は作業が再び変わるまで隠れます。
- 一覧は実行が終わったとき、パネルを開いたとき、{{ui:review.refresh}}を押したときにgitを読み直します。描画のたびには読みません。
- worktreeペインと子ペインの行には、マージ前チェックの要約({{ui:review.checks.ok}}または警告の数)が付きます。押すとそのペインの{{ui:git.checks.tab}}タブが開きます([チェック](#checks))。要約は最後に読んだチェックとアプリがすでに知っていること(未コミットのファイル、残りのやること、ペインのPR状態)から作り、この一覧のためにghを呼ぶことはありません。

## コミット・PR {#git}
ワークスペースのgit作業を一つのパネルで行います。サイドバーのワークスペースメニューの{{ui:git.workbench.open}}、ワークスペースのヘッダーの{{ui:header.tools}}メニューとブランチ表示、入力欄の`/git`で開きます。worktreeペインから開くと、そのペインのworktreeで作業します。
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
