---
title: Mightyオーケストレーション
order: 6
section: delegation
---
Mightyオーケストレーションは、エージェントのペインが作業している間に、別の作業を隣の子ペインに任せて並行して進める機能です。子は親と同じエージェント(Claude、Codex、Antigravity)で実行され、3つのうち別のエージェントでも実行できます([CodexとAntigravity](#agents))。子ペインはそれぞれ自分のgit worktreeとブランチで作業するので互いのファイルに触れず、終わったらサイドバーのカードから結果を親のブランチにマージします。以前の名前はエージェント委任です。

子ペインを開く方法は二つあります。

- **自分で起動する**: 実行中のClaudeペイン、または子がファイルを変更できるモードのCodex・Antigravityペイン([CodexとAntigravity](#agents))に次のリクエストを書き、{{kbd:⌘Enter}}を押します。リクエストが新しいworktreeの子ペインですぐに実行されます([新しいworktreeで実行する](#worktree))。
- **Claudeに分けて任せる**: Claude(またはCodex)に、作業を分けて子ペインに任せるよう頼みます。エージェントが子を作り、レポートを読み、マージまで行います([Claudeに分けて任せる](#delegate))。

> [!warning]
> 実験的な機能です。初期状態でオンで、設定でオフにできます。まずは練習用のリポジトリで試してください。

## 全体の流れ {#overview}
自分で起動するときの流れです。

1. gitリポジトリのフォルダーをワークスペースとして開き、Claudeのペインで作業を頼みます。
2. Claudeが作業している間に次のリクエストを書き、{{kbd:⌘Enter}}を押します。実行中の作業はそのまま続き、このペインの隣に子ペインが開いてリクエストをすぐに実行します。
3. 子ペインはサイドバーで親ペインの下に一段下げて表示され、横に状態が付きます。
4. 子が作業を終えてコミットし、レポートを残すと、状態が{{ui:delegation.child.state.reported}}になります。
5. 子のカードで{{ui:delegation.card.merge}}ボタンを押し、結果を親のブランチに取り込みます。
6. マージされると、worktreeにコミットしていないファイルがなければ、子ペインとworktree、ブランチをすぐに片付けます。ファイルが残っていれば一覧を見せ、{{ui:worktree.mergedCleanup.confirm}}か{{ui:worktree.mergedCleanup.keep}}を選べます。マージした内容は親のブランチに残ります。

![[delegation-tree]]

| したいこと | 方法 |
|---|---|
| 今の作業のあとに続けて実行 | {{kbd:Enter}}({{ui:composer.busySend.title}}が{{ui:composer.busySend.queue}}のとき、既定) |
| 今の作業とは別に、すぐ実行 | {{kbd:⌘Enter}}または{{ui:queue.worktree}}ボタン、実行中に{{ui:composer.busySend.title}}で選んだエージェントで{{kbd:Enter}}、またはキューの行の{{ui:queue.runNow}}ボタン |
| 結果を親のブランチに取り込む | カードの{{ui:delegation.card.merge}}ボタン |
| マージを取り消す | カードの{{ui:delegation.card.undo}}ボタン |
| 結果を捨てる | カードの{{ui:delegation.card.discard}}ボタン |

## 新しいworktreeで実行する {#worktree}
Claude・Codex・Antigravityペインの実行中にリクエストを書いて{{kbd:⌘Enter}}を押すか、停止ボタンの横にある丸い{{ui:queue.worktree}}ボタン(ブランチのアイコン)を押します。実行中の作業はそのまま続き、リクエストは専用のworktreeを持つ新しい子ペインですぐに実行されます。その間に親ペインで入力を始めていなければ、新しいペインがすぐに画面に出ます。

- 実行中のペインで{{kbd:Enter}}を押すと、初期設定ではリクエストはキューに入り、今の作業が終わったあとに実行されます。{{ui:composer.busySend.title}}でエージェントを選んでおくと、{{kbd:Enter}}でもそのエージェントの新しいworktreeですぐ実行します(下記)。入力欄の案内文に、{{kbd:Enter}}の今の働きが表示されます。
- 新しいworktreeは、作れる場所でだけ使います。コミットのあるブランチをチェックアウトしたgitリポジトリである必要があります。それ以外の場所(gitリポジトリでない、まだコミットがない、ブランチではなくコミットをチェックアウトしている)では、{{kbd:⌘Enter}}は{{kbd:Enter}}と同じようにリクエストをキューに入れます。
- 子は親の最後のコミットから始まります。ブランチ`mighty/<子のid>`ができ、worktreeはプロジェクトフォルダーの外(Macは`~/.mightycode/worktrees/<子のid>`、Windowsは`%USERPROFILE%\.mightycode\worktrees\<子のid>`)にできるので、親の作業には触れません。親のフォルダーでまだコミットしていない変更は、子には渡りません。
- ペインと同じエージェントの子は、親ペインの権限モード、モデル、{{ui:composer.effort.label}}、その他の実行設定(高速モード、Web検索、最大ターン数、予算)をそのまま引き継いで実行します。すべてのリクエストをプランモードで始めるスタイルでは、プランモードで始まります。親と同じ表示で開き、親がマイティ表示でスタイルを使っていたなら同じスタイルで始まります(スタイルの進み具合は子の最初のリクエストから別に数えます)。添付ファイルも一緒に渡ります。
- 最初のメッセージは入力したテキストが先に来て、その後にアプリが、子がどこで作業するかを伝え、終わったらコミットしてREPORT.mdを書くよう添えます。そうするとカードからマージできます。スラッシュコマンド(`/`で始まるテキスト)は入力したとおり単独で実行され、アプリの案内は子ペインの次のリクエストとして続くため、コマンドの引数になりません。
- 別のエージェントでリクエストを実行するには、実行中に入力欄の下の行の{{ui:composer.busySend.title}}で「worktree · Codex」のようにClaude、Codex、Antigravityから選び、{{kbd:Enter}}で送ります。テキストがなく添付ファイルだけのリクエストはキューに入ります。{{kbd:⌘Enter}}(Windowsでは{{kbd:Ctrl+Enter}})と{{ui:queue.worktree}}ボタンは、いつもペインと同じエージェントです。グレーの項目には実行できない理由が出ます。CLIがインストールされていないかサインインしていない({{ui:menu.settings}} › {{ui:settings.nav.tools}}で確認)、ファイルを変更できるモードがない、のいずれかです。自分で始める子の数に制限はありません。別のエージェントの子は、新しいペインを追加するときと同じく、そのエージェントで最後に使ったペインの権限モード、モデル、{{ui:composer.effort.label}}、その他の実行設定をそのまま使います(そのモードでファイルを変更できないときは次の規則)。そのエージェントのペインがまだなければ、ファイルを変更でき、ペインのモードが許さないことはしない自分のモードのうち一番広いモードで始まります([CodexとAntigravity](#agents))。子はペインと同じ表示で開きますが、スタイルは引き継ぎません。その子を作れないか始められないときは、テキストと添付ファイルは入力欄に戻り、会話に理由が書かれます。ペイン自身には送りません。ペインのエージェントはそのモードで子を持てないが別のエージェントなら持てるときは、{{ui:queue.worktree}}ボタンは表示されず、{{ui:composer.busySend.title}}では別のエージェントだけを選べ、{{kbd:⌘Enter}}はリクエストをキューに入れます。
- すでにキューにあるリクエストも、その行の{{ui:queue.runNow}}ボタンで同じように送れます。エージェントはボタンの前のエージェント選択で選びます(既定はペインのエージェント)。その子を作れない、または始められないときは、リクエストはキューの先頭に戻り、会話に理由が書かれます。
- 子ペインは同じエージェントのふつうのペインと同じように使えます。承認カードに答え、追加のリクエストを送り、権限モードを変えられます。
- 自分で起動した子について、親ペインのClaudeは通知を受け取りません。親が任せた作業ではないからです。親のツールもこの子を一覧に出さず、マージも追加の指示もできません(`human_started`)。サイドバーで状態を確かめ、カードのボタンを自分で使ってください。
- 親ペイン一つが開いておける子の数に制限はなく、ディスクの空きが10 GB必要です。終わった子ペインは閉じるか破棄して整理してください。
- 空きが10 GBに足りず子が拒否されたとき、または空きがそれを下回ったとき、ウィンドウ上部のバナーとシステム通知(スマートフォンにはプッシュ)でお知らせします。バナーの {{ui:diskCleanup.bannerAction}} ボタンか、作業スペースメニューの {{ui:diskCleanup.menu}} 項目で整理ウィンドウが開きます。マージ済みや閉じた子、閉じたペインとボットの worktree、どこからも使われていない残りのフォルダー、git が無視するビルドキャッシュ(`target`、`node_modules` など)を、サイズと最終使用日時とともに表示します。未コミットの変更や未マージのコミットがある worktree は既定で外れ、残すものは固定できます。{{ui:diskCleanup.apply}} を押すと空けた容量を知らせ、容量不足で拒否された委任を再試行するか尋ねます。
- 子を作れないとき、または作った後で起動できなかったとき(ディスクが足りない、worktreeや最初の実行が失敗したなど)は、ペインの会話に理由が残ります。そのとき、テキストは{{kbd:Enter}}を押したときと同じようにそのペインの次のリクエストになります。キューがいっぱいなら入力欄に戻ります。起動できなかった子は、カードから破棄するまで一覧に残ります。
- 子ペインやMightyオーケストレーションをオフにしたペインでは、{{kbd:⌘Enter}}も{{kbd:Enter}}と同じようにキューに入れます。スマートフォンから実行中のペインに送った内容も、常にキューに入ります。人が送った内容が実行中のタスクに割り込むことはありません。

## ペインごとの worktree {#pane-worktree}
1 つのワークスペースで複数のエージェントペインを同時に動かせるよう、ワークスペースのエージェントペインも子ペインと同じように自分の git worktree とブランチで作業できます。互いのファイルを上書きせず、終わったらペインの上のバーからワークスペースのブランチにマージします。

- **worktree で開くとき**: 同じワークスペースにワークスペースフォルダーで作業するエージェントペインが既に開いていると、新しいエージェントペインを開くときに {{ui:paneWorktree.choice.worktree}}、{{ui:paneWorktree.choice.always}}、{{ui:paneWorktree.choice.sameFolder}} から選びます。サイドバーのワークスペース行の右クリックメニュー {{ui:paneWorktree.menu.mode}} で {{ui:paneWorktree.mode.ask}}、{{ui:paneWorktree.mode.further}}、{{ui:paneWorktree.mode.every}} のいずれかに決めておけます。{{ui:paneWorktree.mode.every}} にすると最初のペインも worktree で作業し、ワークスペースフォルダーはマージを受けるだけになります(ワークスペースフォルダーで作業中のペインがあるとマージが止まるためです)。スマートフォンから開いたペインはこの設定に従い、確認する設定ならワークスペースフォルダーで開きます。以前のセッションを続けるペインは常にワークスペースフォルダーです。
- **作り方**: 子ペインと同じ規則です。ワークスペースのブランチの最新コミットから `mighty/<ペイン id>` ブランチを作り、worktree は `~/.mightycode/worktrees/<ペイン id>` にできます。git リポジトリでないなど作れない場合は理由を示し、同じフォルダーでのみ開けます。
- **SSH ワークスペース**: worktree はそのマシンの `~/.mightycode/worktrees/<ペイン id>` に作られ、マージ・コミット・取り消し・破棄、コピーと準備コマンドもそのマシンで同じ規則で行います([SSH マシン](remote.md#ssh))。
- **エージェントへの案内**: ペインの最初のリクエストにアプリが一段落を添え、エージェントが自分の worktree とブランチ、PORT を知り、終わったらコミットするようにします。マージはアプリから人が行います。
- **バー**: ペインの上に、ブランチとベース、ベースにないコミット数(↑)、その後ベースが進んだコミット数(↓)、コミットしていない変更ファイル数(±、クリックで表示)、PORT(クリックで localhost を開く)を表示します。変更が残っているとボタンが {{ui:paneWorktree.bar.commitMerge}} になり、新しいファイルも含めてコミットしてからマージします。マージするものがないときは、ボタンは表示されません。秘密情報らしい新しいファイルや 5 MB を超える新しいファイルはコミットせず、知らせます。バーからのマージが終わると、コミットしていないファイルがなければworktreeとブランチを削除してペインを閉じます。ファイルが残っていれば一覧と一緒に、それも削除するか尋ねます（スマホからのマージでは、残りがないときだけ片付けます）。
- **残っているworktreeの片付け**: アプリが起動して少しすると、どのペインや記録も使っていないworktreeフォルダーや `mighty/*` ブランチがないかを見ます。あれば一覧（未マージのコミット、未コミットのファイルを表示）を見せ、{{ui:worktree.leftovers.confirm}}か尋ねます。
- **競合**: マージが競合で止まると {{ui:paneWorktree.bar.resolve}} ボタンが現れます。押すとエージェントにベースブランチを取り込み、競合を解決してコミットするよう依頼します。
- **バーのメニュー**: {{ui:paneWorktree.bar.changes}}(ベースとの差分のあるファイルと diff)、{{ui:paneWorktree.bar.terminal}}、{{ui:paneWorktree.bar.finder}} (Windows: {{ui:menu.showInExplorer}})、直近のマージの取り消し(その後ワークスペースフォルダーが変わっていない場合のみ)、{{ui:paneWorktree.bar.pr}}(確認後にブランチを origin にプッシュし、強制はしません。GitHub ならプルリクエスト作成ページを開きます)、{{ui:paneWorktree.bar.discard}}(このペインのブランチから分かれた子ペインがあると拒否します)。
- **準備**: ワークスペース行のメニュー {{ui:paneWorktree.menu.copy}} に書いたファイル(例: `.env`)を新しい worktree にコピーし、{{ui:paneWorktree.menu.setup}} を 1 回実行します。ペインの実行には `PORT`、`MIGHTY_WORKSPACE_FOLDER`、`MIGHTY_WORKTREE` 環境変数と[ポート範囲](#mighty-yaml)の変数が入ります。
- **閉じるときと一覧**: マージしていない作業がなければ、ペインを閉じると worktree も削除します。作業が残っていれば保持し、ワークスペース行のメニュー {{ui:paneWorktree.menu.list}} からペインとして開き直す、マージする、削除することができます。
- **レビュー待ち**: 作業が終わって変更が残ったworktreeペインと子ペインは[{{ui:review.open}}](layout.md#review)に集まります。バーのメニューの{{ui:editor.openFolder}}は、ペインが作業するフォルダを外部エディタで開きます。

## Issue から始める {#issues}
GitHub・Linear・Jira・GitLab の Issue や MightyWork のタスクを選んで、すぐに作業を始めます。ワークスペースのヘッダーの {{ui:header.tools}} メニュー、またはサイドバーのワークスペースの右クリックメニューにある {{ui:integrations.menu.browse}} で一覧を開きます。

- **接続**: 同じメニューの {{ui:integrations.menu.settings}} で行います。GitHub は `gh` を使います。{{ui:integrations.tracker.section}} で Linear、Jira、GitLab、MightyWork を選び、{{ui:integrations.tracker.enabled}} をオンにします。
  - Linear: {{ui:integrations.tracker.linearToken}} と {{ui:integrations.tracker.linearTeam}}(空欄ですべてのチーム)。
  - Jira Cloud: {{ui:integrations.tracker.jiraSite}}(`https://チーム.atlassian.net`)、{{ui:integrations.tracker.email}}、{{ui:integrations.tracker.jiraToken}}、{{ui:integrations.tracker.jiraProject}}。
  - GitLab: `glab` がインストールされログイン済みならそれを使い、なければ {{ui:integrations.tracker.gitlabToken}} を入れます。{{ui:integrations.tracker.gitlabProject}} とアドレスは空欄なら `origin` から読みます。
  - MightyWork ではプロジェクトキー（例 `MC`）を入力します。MCP ハブで `mightywork`（`https://mightywork.duckdns.org/mcp`）にログインするか、MCP トークンを入力します。保存したトークンが優先され、ハブのログインはハブで管理します。{{ui:integrations.tracker.test}} で保存して接続を確認します。{{ui:integrations.tab.mightywork}} でキー、タイトル、タグを検索し、説明とチェックリストを確認してから、入力欄に添付するか新しいペインや worktree で開始できます。ステージ変更と PR コメントは既定でオフで、書き込み権限が必要です。 一覧にはステージごとに最大 200 件のタスクが表示されます。上限を超えると、検索時に最大 10 件の候補を追加で確認します。{{ui:integrations.filter.mine}} では一覧内のみを検索します。
  - ここで入力したトークンは OS のキーチェーン(Mac のキーチェーン、Windows の資格情報マネージャー)にだけ保存され、画面、ログ、状態ファイルには残りません。{{ui:integrations.tracker.test}} で確認し、{{ui:integrations.auth.logout}} で削除します。
- **一覧**: オンにしたトラッカーごとにタブができます。{{ui:integrations.filter.mine}}、{{ui:integrations.filter.open}}、{{ui:integrations.filter.all}} で絞り込み、最初に選ばれるチップは {{ui:integrations.tracker.filter}}({{ui:integrations.tracker.filterMine}}、{{ui:integrations.tracker.filterOpen}})に従います。
- **{{ui:integrations.action.startWorktree}}**: Issue ごとに[専用の worktree](#pane-worktree) を持つペインを開きます。Linear・Jira・GitLab の Issue のブランチは `<接頭辞>/<キー>-<タイトル>`(例: `lin/ENG-123-fix-login`、`jira/PROJ-7-…`、`gl/12-…`)で、GitHub の Issue は `mighty/<ペイン id>` のままです。Issue のタイトル、本文(Jira の本文は Markdown に変換)、子項目、リンクが最初の依頼に入ります。worktree バーに連携した Issue のチップが表示され、クリックで Issue を開きます。
- **PR**: Git ワークベンチで PR を作ると、本文の末尾に Issue のリンクが付きます(本文が空ならコミットの件名一覧と一緒に)。
- **{{ui:integrations.tracker.writeBack}}**: トラッカーごとにスイッチでオンにします。{{ui:integrations.tracker.writeStart}}、{{ui:integrations.tracker.writePr}}、{{ui:integrations.tracker.writeMerge}}、{{ui:integrations.tracker.commentPr}}(MightyWork 以外は既定でオン)。Linear はチームの started・completed の状態へ、Jira は名前の合う遷移で、GitLab は `In Progress`・`In Review` ラベルとクローズで動かします。書き込んだ結果はペインの記録に残ります。GitHub には書き込みません。

## 会話の分岐 {#fork}
積み上げた文脈をそのままに別の方法を試したいとき、画面の会話を引き継いだ新しい画面を新しいworktreeで開きます。元の画面の会話とファイルはそのままです。

- **開く場所**: 画面の···メニューの{{ui:fork.menu.pane}}、または結果ブロックの見出しの右クリックメニューの{{ui:fork.menu.here}}（そのリクエストまでの会話）。実行中の画面は終わってから分岐できます。
- **worktree**: 元の画面のHEADから`mighty/fork-<短いid>`ブランチとworktreeを作ります。元がworktree画面なら、元と同じ基準ブランチへマージします。コピーするファイル、準備コマンド、`.mighty.yaml`、[ポート範囲](#mighty-yaml)はほかのworktree画面と同じです。
- **コミットしていない変更**: {{ui:fork.dialog.carry}}（既定でオン）にすると、元の変更ファイルと新しいファイルを新しいworktreeへ移します（`git stash create`で元に触れずに作り、新しいworktreeに適用します）。gitignoreのファイルは移しません。移せないときは元をそのままにし、新しい画面の記録に理由を残します。
- **会話の引き継ぎ**: ClaudeとCodexは最初のリクエストでCLIが元のセッションを新しいセッションに複製します（Claude `--fork-session`、Codex `exec fork`）。元のセッションは変わりません。Antigravity、opencode、Hermes、piと、最後ではないリクエストから分岐したときは、最初のリクエストの前に最後のリクエスト、計画、最後の結果、変わったファイルの一覧をまとめた要約（最大12,000文字、秘密に見える行は削除）を付けます。CLIが元のセッションを見つけられないときは次のリクエストに要約を付けます。
- **表示**: 新しい画面はサイドバーで元の下に字下げして表示され、画面の上に元の名前と元の画面へ移るボタンがあります。スマートフォンの画面情報にも`forkedFrom`として入ります。
- **SSH ワークスペース**: 分岐した画面の worktree はそのマシンに作られ、コミットしていない変更もそのマシンで移します(新しいファイルはリンクをたどらず、すでにあるファイルを上書きしません)。Claude の会話記録もそのマシンで新しいフォルダー名へコピーします。マシンに届かないときは分岐せず、理由を知らせます。

## 比較実行 {#compare}
難しい作業は、いくつかのやり方を試して一番よいものを選ぶほうが早いことがあります。1 つの依頼を同じ基準コミットから複数のエージェント(または同じエージェントを複数回、たとえば Claude を 3 つ)に同時に任せ、結果を並べて比べて 1 つをマージします。

- **開始**: 入力欄に依頼を書き、待機中のペインでは送信ボタンの右クリックメニュー、実行中のペインでは {{ui:composer.busySend.title}} メニューから {{ui:compare.menu}} を選びます。選択画面でエージェントとモデルの行を選び({{ui:compare.picker.add}}。同じエージェントを何度でも入れられます)、{{ui:compare.picker.base}}(既定は HEAD、このブランチの最近のコミットから)と、必要なら {{ui:compare.picker.test}}(`.mighty.yaml` の実行アクションやタスク)を選んで {{ui:compare.picker.start}} を押します。
- **選べるエージェント**: いま子を作れるエージェント(Claude、Codex、Antigravity のうちインストール・ログイン済みで、ファイルを変更できるモードがあるもの)だけが表示されます。行は最大 4 つです。自分で開いた子と `delegate` が作った子には数の制限がありませんが、比較実行の子は 1 つのペインに 4 つまで開けます(そのペインのすべての比較実行の合計で、SSH ワークスペースでも同じ)。そのため 2 回目の比較実行では、1 回目の子をマージ、破棄、または閉じるまで、残りの枠の分だけ選べます。
- **実行**: 行ごとに [新しい worktree で実行](#worktree) と同じ子ペインが、同じ依頼、同じ基準コミット、それぞれの [ポート範囲](#mighty-yaml) で同時に開きます。行でモデルを選ぶと、その子はそのモデルで実行します。ある行が開始できなければその列に理由が残り、ほかはそのまま進みます。
- **予算**: 1 日の予算を設定していて、今日の利用額に予想コストを足すと超えそうなときは、開始前に警告します。予想コストは、使用量台帳の直近 30 日の記録から同じエージェント・モデルの 1 回の実行の平均を子ごとに足したおおよその値です(そのモデルの記録がなければエージェントの平均、それもなければ子ごとに $1)。
- **まとめカードと{{ui:compare.view.title}}**: 開始したペインの下、サイドバーにカードが出て、押すと {{ui:compare.view.title}} が開きます。列ごとにエージェントとモデル、状態、基準に対する変更ファイル数と +/− 行(`git diff --shortstat <基準>...<ブランチ>`)、所要時間、使用量台帳のコスト、選んだテストの結果(子が報告するとその worktree で 1 回実行)が表示され、{{ui:compare.action.open}}、{{ui:compare.action.diff}}、{{ui:compare.action.merge}}、{{ui:compare.action.discard}} のボタンがあります。まとめはペインの状態に保存されるので、アプリを開き直しても開けます。
- **選ぶ**: {{ui:compare.action.merge}} は報告を終えた子だけで、カードのマージと同じ規則とマージ前チェックを通ります。マージが終わると、残りの子をまとめて破棄するか尋ねます。マージの取り消しは子のカードからそのままできます。{{ui:compare.view.dismiss}} はカードだけを消し、子は残ります。
- スマートフォンのペイン情報には `compareRuns` として入りますが、スマートフォンの画面にはまだ表示されません。
- **SSH ワークスペース**: 子ごとにそのマシンに worktree のペインが一つでき、選んだコミットから始まり、依頼がそのペインの最初の実行になります。そのマシンで動くエージェント(Claude、Codex、Antigravity、pi)だけを選べます。マージは worktree バーの {{ui:paneWorktree.bar.commitMerge}} と同じ(マージ前チェックを含む)で、破棄はバーの破棄と同じです。テストはそのマシンで `.mighty.yaml` の実行アクション・タスクから選びます。マシンに届かないときは子を作らず、マージは失敗し、破棄は止まります。

## ポート・実行アクション・後片付け {#mighty-yaml}
リポジトリの最上位にある `.mighty.yaml` に、worktree ごとのポート、実行アクション、worktree を消すときに動かす後片付けコマンドを書けます。このファイルのコマンドは {{ui:projectTasks.title}} パネルで {{ui:projectTasks.approve}} を押した後にだけ実行され、ファイルが変わると再び承認が必要です。リモートのワークスペースでは使いません。

```yaml
version: 1
worktree:
  setup: npm ci
  teardown: docker compose down -v
  teardownTimeoutSeconds: 60
  ports: 10
run:
  dev:
    command: npm run dev -- --port $MIGHTY_PORT
  e2e:
    command: npm run test:e2e
    concurrent: false
    url: off
```

- **ポート範囲**: worktree ごと(メインのチェックアウトも)に、ほかと重ならないポートを `ports` 個(既定 10 個)41000 番から割り当てます。ほかのプログラムがすでに待ち受けているポートは飛ばします。割り当てはアプリのデータフォルダーの `ports.json` に残り、worktree を消すと返されます。アプリを閉じている間に消えた worktree のポートは次の起動時に返されます。`ports: 0` なら割り当てません。バーに `:41010–41019` のように表示されます。
- **環境変数**: 準備コマンド、後片付けコマンド、実行アクション、タスク、worktree ペインのエージェントに `MIGHTY_PORT`(最初のポート)、`MIGHTY_PORT_COUNT`、`MIGHTY_WORKTREE_NAME`、`MIGHTY_ROOT_PATH`(メインのチェックアウト)、`MIGHTY_WORKTREE_PATH` が入ります。コマンド中の `$MIGHTY_PORT` はシェルが展開します(Windows の cmd では `%MIGHTY_PORT%`)。`worktree.env` ではこれらの名前を使えません。
- **実行アクション(`run`)**: {{ui:projectTasks.title}} パネルの {{ui:projectTasks.runActions}} 欄に、アクションごとの状態と {{ui:projectTasks.start}}・{{ui:projectTasks.stop}} ボタンが表示されます。出力に `http://localhost:<ポート>` のようなアドレスが見つかるとリンクで表示し(`url: auto`、既定)、そのポートが worktree の範囲外なら {{ui:projectTasks.urlOutside}} と知らせます。`url` にアドレスを書くとそのアドレスを、`off` なら何も表示しません。`concurrent: false` のアクションには {{ui:projectTasks.notConcurrent}} の印が付き、開始すると同じリポジトリのほかの worktree で動いている同じアクションを先に止めます。実行中のアクションはバーにも表示されます。
- **後片付け(`teardown`)**: worktree を破棄するとき、またはマージしたペインを閉じて worktree を消すとき、まずその worktree の実行アクションを止め、worktree フォルダーで後片付けコマンドを実行します。`teardownTimeoutSeconds`(既定 60 秒)以内に終わらなければ止めます。失敗しても止めても worktree は消し、結果はペインの記録と {{ui:projectTasks.title}} パネルに残ります。
- **個人設定**: `.mighty.local.yaml` に同じキーを書くとその値が優先されます。実行アクションは名前ごとに上書きします。

## ターン終了時の検証 {#verify}
`.mighty.yaml` の `verify` に型チェック、リント、ユニットテストなどのコマンドを書いておくと、エージェントペインのリクエストが正常に終わるたびにそれを実行して結果を確かめます。失敗すると失敗の要約を同じエージェントに次のリクエストとして送って直させ、もう一度確かめます。ほかのコマンドと同じく {{ui:projectTasks.title}} パネルで {{ui:projectTasks.approve}} を押してからだけ実行され、`verify` を追加・変更すると再承認が必要です。承認前の一覧に `verify:` 行でコマンドがそのまま表示されます。

```yaml
verify:
  commands:
    typecheck: npx tsc --noEmit
    test:
      command: npm test
      cwd: web
      timeoutSeconds: 600
  maxRounds: 2
  when: changed
  browser:
    runAction: dev
    paths: [/, /settings]
```

- **いつ**: リクエストが正常に終わったときだけです。停止・失敗したとき、承認や質問を待っているとき、キューに次のリクエストがあるときは行いません。委任した子ペイン、比較実行の子、ミラーペインも対象外です。`when: changed`（既定）はリクエストがファイルを変えたときだけ、`always` は毎回確かめます。スナップショットで変更がわからないフォルダでは確かめます。
- **どこで**: リクエストが作業したフォルダ（worktree ペインならその worktree）、`cwd` があればその下のフォルダで順に実行します。実行アクションと同じ環境変数（`MIGHTY_PORT` など）と `worktree.env` が入ります。コマンドごとに `timeoutSeconds`（既定 300 秒）以内に終わらなければ失敗です。SSH ワークスペースはそのマシンで実行し、[サンドボックス](approvals.md#sandbox)をオンにしたワークスペースはエージェントの実行と同じサンドボックスの中で実行します（準備できなければ実行しません）。
- **自動修復**: 失敗したコマンドごとに出力の最後の 40 行を集め（秘密値に見える行と `worktree.env` の値は消し、合計 6,000 文字以内）、「検証失敗 — 修正してください」というリクエストで送ります。エージェントが終わるともう一度確かめます。
- **止まるとき**: 合格すれば終わります。修復リクエストを `maxRounds` 回（既定 2、0〜5）送っても失敗するとき、修復後も同じエラー（時刻や数字を除いた出力が同じ）が出るとき、人がそのペインに何かを送るか実行を止めたとき、修復リクエストが正常に終わらなかったときに止まります。人が止めた場合以外は OS の通知とスマートフォンの通知で知らせます。`maxRounds: 0` なら確かめるだけで修正は頼みません。[1 日の予算](settings.md#schedules)は超えても警告だけで、修復は止めません。
- **ブラウザ点検（`browser`）**: [プレビュー](terminal-files-browser.md#live-preview) と同じ順序でブラウザーを選びます。Mac では最初に Chrome for Testing を探します。専用プロファイルでウィンドウを表示せずに起動し、開発サーバーの `paths`（既定 `/`）を開いて、コンソールエラー、捕捉されない例外、失敗したリクエスト（4xx・5xx、ネットワークエラー）、アクセシビリティツリーの要約とスクリーンショットを残します。アドレスは `url`（このコンピュータのアドレスのみ）か、`runAction` で選んだ実行アクションが出力したアドレスで、この worktree の[ポート範囲](#mighty-yaml)やその実行アクションのポート以外のアドレスは開きません。ブラウザはダウンロードせず、インストールされていなければそう書いて残りの検証はそのまま行います。エージェントも `mighty_browser_check` ツールで同じ点検を自分で行えます。 スクリーンショットはウィンドウごとのフォルダーに保管され、エージェントがツールを呼ぶと画像として受け取ります（`viewport` は desktop か phone、`theme` は light か dark）。ページがこの worktree 外のアドレスへ移ろうとすると止め、そのページを失敗として記録します。
- 結果は結果カードの[検証レシート](agent-pane.md#verify-receipt)に残ります。

## Claudeに分けて任せる {#delegate}
親ペインの会話と実行結果にある**報告のまとめ**で、依頼ごとに子ペインの最新の報告回数、承認待ち、起動失敗を確認できます。**全履歴**を開くと通知の原文を受信順に確認できます。会話では以前の回答も元の位置に表示されます。新しい依頼は別にまとめます。

ClaudeかCodexのペイン(親)が作業を分けて、ほかのペイン(子)に任せることもできます。別のエージェントを指定しなければ、子は親と同じエージェントです。子がレポートすると、親が通知を受け取ってレポートを読み、結果をマージするかどうかを決めます。ClaudeとCodexの親は、MacアプリとWindowsアプリの両方で使えます。

1. gitリポジトリのフォルダーをワークスペースとして開き、Claudeのペインを開きます。このペインが親です。
2. 「delegateツールでMightyの子ペインを二つ開いて、この作業を分けて任せて」のように、ツール名を入れて頼みます。「分けてやって」とだけ言うと、Claudeが自分の中のサブエージェントで済ませることがあります。
3. 子ペインは親の隣に開き、サイドバーでは親の下に一段下げて表示されます。

- 親が使うツールは`delegate`(任せる。`agent`で子のエージェントを`claude`、`codex`、`antigravity`から指定できます)、`list_children`(子の一覧)、`child_status`(状態とレポートを読む)、`merge`(マージ)、`follow_up`(追加の指示)、`discard`(破棄)です。`discard`は失うもののない子だけを破棄します。まだマージしていない作業がある子は、カードからあなただけが破棄できます([破棄](#discard))。
- 子ごとにブランチ`mighty/<子のid>`とworktree(Macは`~/.mightycode/worktrees/<子のid>`、Windowsは`%USERPROFILE%\.mightycode\worktrees\<子のid>`)ができます。子は親の最後のコミットから始まります。
- 任せた作業はTASK.mdに、結果はREPORT.mdに書かれます。どちらもworktree内のgitが無視するフォルダーにあり、コミットされません。
- 子の権限モードは親が選んだモードで、親のペインのモードより広くできません。別のエージェントの子は、親のモードがしないことはできません。親のモードが確認せずにファイルを変更するとき(編集承認モードかautoモードのClaude、{{ui:permission.label.onRequest}}か{{ui:permission.label.acceptEditsCodex}}モードのCodex、{{ui:permission.label.acceptEdits}}モードのAntigravity、{{ui:permission.label.fullAccess}}モードのどのエージェントも)だけ確認せずにファイルを変更し、親のモードがファイルを変更できるときだけ確認したうえでファイルを変更し、親のモードが確認せずにシェルコマンドを実行するとき(autoモードのClaude、{{ui:permission.label.defaultCodex}}か{{ui:permission.label.acceptEditsCodex}}モードのCodex、{{ui:permission.label.fullAccess}}モードのどのエージェントも)だけ確認せずに実行し、{{ui:permission.label.fullAccess}}の下でだけフルアクセスを持ちます。そのため、シェルコマンドの前に確認するClaudeの編集承認モードの下では、Codexの子は{{ui:permission.label.acceptEditsCodex}}ではなく{{ui:permission.label.onRequest}}になり、プランモードか手動モードのClaudeのペインはCodexやAntigravityの子をまったく持てません。広げられるのはあなただけで、実行と実行の合間に、子ペインの入力欄の権限メニューかスマートフォンの設定から行います。
- 子ペインは親ペインと同じ表示({{ui:graph.view.diagram}}, {{ui:graph.view.timeline}}のうち同じもの)で開きます。
- 親は子の承認カードに答えられません。子ペインにカードが出たら、そのペインであなたが答えてください。
- 一つの親が`delegate`ツールで作って開いておける子の数に制限はありません。子はさらに委任できません。終わった子ペインは閉じるか破棄して整理してください。ディスクの空きが10 GB未満だと委任は断られます。
- 親は通知で子のレポートを知り([通知と保留](#notices))、`follow_up`で追加の指示を送り([追加の指示](#follow-up))、`merge`でマージします([マージ](#merge))。

### 最初から入っている調整の案内 {#multi-agent}
アプリを初めてインストールすると、{{ui:sharedMemory.open}}の{{ui:sharedMemory.tab.user}}タブに`multi-agent`という記憶が一つ入っています。エージェントが自分でコードを変更する代わりに、新しい作業を子ペインに任せ、レポートを検査してマージし、マージした子ペインを破棄するようにする案内です。すべてのワークスペースのエージェントの実行に一緒に渡されます。

- 子ペイン、ボット、ループとして実行中のときや、`delegate`ツールを使えないとき(例: gitリポジトリではないフォルダー)は、任された作業を自分で行うように書かれています。
- [ワークスペースのヘッダー](layout.md#header-tools)の{{ui:header.tools}}メニューから{{ui:sharedMemory.open}}を開いて、内容を変更するか削除します。残したまま渡さないようにするには、{{ui:sharedMemory.autoInject}}をオフにします。削除した案内が再び作られることはありません。
- 初めて起動したときのアプリの言語で入り、あとでアプリの言語を変えても内容はそのままです。すでに使っているアプリをアップデートしたときは追加しません。
- ユーザー共通のメモリをほかのデバイスと同期すると、手を加えていないこの案内は、そのデバイスで書いた`multi-agent`(書いたあとに削除したものも含む)の状態に置き換わります。手を加えていないこの案内を削除すると、このデバイスからだけ削除されます。

## CodexとAntigravity {#agents}
MightyオーケストレーションはCodexとAntigravityのペインでも使えます。既定では、子は親のエージェントで実行されます。Codexペインの子はCodexペイン、Antigravityペインの子はAntigravityペインです。

どのエージェントも3つのエージェントのどれの子でも持てます。実行中の{{ui:composer.busySend.title}}かキューの行のエージェント選択で選ぶか([新しいworktreeで実行](#worktree))、ClaudeかCodexの親が`delegate`の`agent`(`claude`、`codex`、`antigravity`)で指定します。子は下に書いた自分のエージェントのルールで動きます。モードも、作業を誰がコミットするかも(Claudeの子は自分でコミットし、CodexとAntigravityの子の作業はアプリがコミットします)子のエージェントに従います。通知とマージは親のエージェントに従います。`delegate`は、知らないエージェント(`agent_unknown`)、インストールされていないかサインインしていないエージェント(`agent_unavailable`)、子のエージェントのモードでないか、そのモードではファイルを変更できないか、親のモードより多くのことができるモードを拒否します(モードの比べ方は[Claudeに分けて任せる](#delegate)にあります)。

- **子が作業できるモード**: 子は親の権限モードで始まるため、CodexとAntigravityのペインは、子がファイルを変更できるモードでだけ{{kbd:⌘Enter}}で子を起動します。Codexは{{ui:permission.label.acceptEditsCodex}}・{{ui:permission.label.onRequest}}・{{ui:permission.label.fullAccess}}、Antigravityは{{ui:permission.label.acceptEdits}}・{{ui:permission.label.fullAccess}}です。それ以外のモードでは、{{kbd:⌘Enter}}はこれまでどおりリクエストをキューに入れます。
- **Codex**のペインに委任ツールが付くのは{{ui:permission.label.acceptEditsCodex}}と{{ui:permission.label.fullAccess}}のときだけです。{{ui:permission.label.defaultCodex}}ではCodexがツールを断り、{{ui:permission.label.onRequest}}ではアプリが表示できない方法で確認を求めるためです。`delegate`は、ファイルを変更できない子のモードを断ります。Codexが`merge`を呼べるのは、実行が{{ui:permission.label.fullAccess}}で始まったときだけで、それ以外は断られる(`merge_human_only`)ので、カードからマージします。実行中のCodexのターンはテキストを受け取れないため、実行中のCodexの親への通知は、その実行が正常に終わったあと次の実行として届き、停止やエラーで終わったときは保留されます。
- **Antigravity**のペインには委任ツールがありません(Antigravityはグローバル設定からしかツールを受け取らず、アプリはその設定を変えません)。子は{{kbd:⌘Enter}}、{{ui:queue.worktree}}ボタン、{{ui:composer.busySend.title}}でだけ起動します。
- CodexとAntigravityの子は、{{ui:permission.label.fullAccess}}でなければ自分のworktreeでコミットできないので、変更をそのまま残すよう案内されます。子の実行がREPORT.mdを変えて正常に終わると、アプリが変更を子のブランチにコミットし(`mighty: <子のid> report r<n>`)、そのコミットで報告を記録します。停止やエラーで終わったときは、次の正常な終了を待ちます。.gitignoreが除く新しいファイル、秘密情報に見える新しいファイル(`.env*`、`*.pem`、`*.key`、`*.pfx`、`*.p12`、`*.ppk`、`id_rsa*`、`id_ed25519*`、`id_ecdsa*`、`id_dsa*`、`credentials*`、`secrets.*`、`.npmrc`、`.pypirc`)、5 MBを超える新しいファイルはコミットせず、後の二つは子ペインに名前を表示します。コミットにはgitに設定した名前とメールアドレスを使い(ないと失敗し、ペインにそう表示します)、署名はしません。worktreeに未解決のマージ競合があるときは何もコミットせず、ペインにそう表示します。
- カードのマージが競合で断られたとき、競合の解決を頼むのはコミットできる子({{ui:permission.label.fullAccess}})だけです。それ以外は、子を{{ui:permission.label.fullAccess}}に切り替えてから子ペインで頼むか、そのworktreeのターミナルで自分で競合を解決してコミットしてください。
- リポジトリのサブフォルダーをワークスペースとして開いた場合、Codexの子はREPORT.mdがあるworktreeの最上位フォルダーにも書き込めて、Antigravityの子にはそのフォルダーが追加されます。

## 子の状態 {#states}
サイドバーに子ごとの状態が表示されます。

| 状態 | 意味 |
|---|---|
| {{ui:delegation.child.state.creating}} | worktreeとペインを作っています。 |
| {{ui:delegation.child.state.running}} | 作業しています。 |
| {{ui:delegation.child.state.waiting}} | 承認や質問へのあなたの答えを待っています。 |
| {{ui:delegation.child.state.reported}} | REPORT.mdを残して実行を終えました。マージできます。報告のあとの実行が何も変えずに終わっても、この状態のままです。 |
| {{ui:delegation.child.state.merged}} | 親のブランチにマージされました。 |
| {{ui:delegation.child.state.ended}} | 新しいレポートなしで実行が終わりました。 |
| {{ui:delegation.child.state.interrupted}} | アプリを終了したため、実行が途切れました。 |
| {{ui:delegation.child.state.failed}} | 子ペインを開始できませんでした。 |
| {{ui:delegation.child.state.closed}} | ペインが閉じられました。マージせずに閉じたか、閉じたときにworktreeが残った場合は破棄するまで一覧に残り、マージしてから閉じた場合は一覧から消えます。 |

子が新しい実行を始めると{{ui:delegation.child.state.reported}}の状態は外れ、もう一度レポートすると次のレポート番号が付きます。子がレポートなしで終わったときは、子ペインで、コミットしてREPORT.mdを書くようにもう一度頼んでください。

## マージ {#merge}
子の結果を親のブランチに取り込む方法は二つあります。

1. **カードの{{ui:delegation.card.merge}}ボタン**: あなたが押します。自分で起動した子は、この方法でだけマージします。早送り(fast-forward)できればそうし、できなければマージコミットをちょうど一つ作ります。先に衝突を調べ、断ったときは理由をカードに表示します。
   子がまだ作業中のとき、親ペインが実行中のとき、親フォルダーにコミットしていない変更があるときは断らずにマージを予約します。カードに何を待っているかが表示され、それが終わると自動でマージされます。子が新しい報告なしで終わると予約は取り消されます。子を作ったときの親ブランチがその後いまチェックアウトしているブランチ(たとえば main)にマージされたか削除されていれば、いまのブランチにマージします。親の `merge` ツールも同じようにブランチに従います。
   マージが通ると、worktreeにコミットしていないファイルがなければ子ペインを閉じ、worktreeとブランチをすぐに削除します。ファイルが残っていれば一覧と一緒に、それも削除するか尋ねます。ほかのダイアログが開いていれば閉じたあとに尋ね、続けてマージした子は一つずつ尋ねます。子のworktreeの中に別のworktreeがあるか、gitが答えられないときは、これまでどおりすぐ破棄するかを尋ね、{{ui:delegation.mergedDiscard.confirm}}を選ぶと子ペインを閉じ、worktreeとブランチを削除します。マージした内容は親のブランチにそのまま残りますが、そのマージは取り消せなくなります。{{ui:delegation.mergedDiscard.later}}を選ぶとカードはそのまま残ります。
   競合で拒否されると、アプリが子ペインに、親ブランチを取り込んで競合を解決し、コミットしてもう一度報告するよう頼みます。カードにそう表示され、子は{{ui:delegation.child.state.running}}になります。子がもう一度報告すると、自動でマージされます。この依頼は報告ごとに一度だけ送られます。子ペインが今すぐ実行を始められないときは送らず、カードには拒否の理由だけが残り、次にマージするときにもう一度試します。依頼を受け取っても開始できなかったときや、子がプランモードで計画を立てただけで終わったときは、子ペインに直接、競合を解決してもう一度報告するよう頼んでください。CodexとAntigravityの子には、{{ui:permission.label.fullAccess}}のときだけ依頼します([CodexとAntigravity](#agents))。
2. **親の`merge`ツール**: Claudeに任せた子だけで使えます。早送りだけを行います。親は`child_status`で得た子のheadを一緒に渡します。子がまだレポートしていない、子か親のフォルダーにコミットしていない変更がある、子のheadが動いた、親のブランチがその間に先へ進んだ(分岐)、または親のブランチがチェックアウトされていない場合は断られ、何も変わりません。このツールで承認カードが出るかどうかは、親のペインの権限モードによります。Codexの親は実行が{{ui:permission.label.fullAccess}}で始まったときだけ使え、ほかのモードでは`merge_human_only`で断られるので、カードからマージします。
   マージが済むと、カードからマージしたときと同じように子を片付けます。コミットしていないファイルがなければ、尋ねずに子のペイン、worktree、ブランチを削除し、残っていれば尋ねます。子を削除したあとは、このマージを{{ui:delegation.card.undo}}ボタンで取り消せません。親はそのあとも`child_status`でレポートを読めます。

> [!tip]
> 子を一つマージすると親のブランチが先へ進むので、残りの子はふつう`merge`ツールで分岐として断られます。そのときはカードの{{ui:delegation.card.merge}}ボタンでマージしてください。

マージの直後に子を片付けなかった場合(ファイルが残っていて残すことにしたときなど)、子が新しい実行を始めるまでは、ペインが開いている間カードに{{ui:delegation.card.undo}}ボタンが残ります。マージした子のペインを閉じるとカードも一覧から消えるので、取り消す可能性があるならペインを閉じる前に取り消してください。親のブランチがそのマージのまま、親のペインが待機中で、コミットしていない変更がないときだけ使えます。取り消すと、ファイルはマージ前の状態に戻り、ペインが開いている子はもう一度{{ui:delegation.child.state.reported}}になります。

> [!note]
> マージはできたのに委任の記録を保存できなかったときは、カードがそう知らせます。マージはそのままで、記録は次の保存で書き直されます。

## 破棄 {#discard}
カードの{{ui:delegation.card.discard}}ボタンは、子のworktreeとブランチを、まだマージしていない作業ごと削除します。マージしていない作業を破棄できるのはあなただけで、親にはできません。マージした子は、マージの直後に尋ねるウィンドウからも破棄できます([マージ](#merge))。

- 確認ウィンドウ({{ui:delegation.discard.title}})は、子のworktreeの中に入っていて一緒に削除されるほかのworktreeをすべて示します。
- その一覧を確認できないときは、確認ウィンドウに破棄ボタンは出ず、何も止めたり削除したりしません。

> [!tip]
> アプリがまだマージしていない作業を勝手に消すことはありません。マージしていない作業が消えるのは、あなたが押す破棄のときだけです。

親の`discard`ツールは、失うもののない子だけを破棄します。調べものだけをしてコミットしなかった子を片付けるときに使います。次の条件をすべて満たす必要があり、一つでも満たさないか、gitが答えられないときは断り、何も変えません。

- その親が任せた子であること。自分で開いた子は断ります(`human_started`)。
- レポート済みかマージ済みで、実行中ではなく、待っている追加の指示がないこと。
- 子のコミットがすべて親のブランチに入っていること。コミットのない子も対象です。マージしていないコミットがあれば`discard_human_only`で断ります。
- worktreeにコミットしていないファイルがなく、中に別のworktreeもないこと。`skip-worktree`や`assume-unchanged`で隠した変更も、コミットしていないファイルとして扱います。gitが無視するファイルのうち、ビルド結果やインストールしたパッケージのようにツールが作ったものだけがworktreeと一緒に削除され、残りはコミットしていないファイルとして扱います。インストールしたnpmパッケージの中で変更または追加したファイルも同じです。
- 子のブランチを別のworktreeがチェックアウトしていないこと。
- 親が`merge`ツールを使えるモードであること。Codexの親は、実行が{{ui:permission.label.fullAccess}}で始まったときだけ使えます。

## ペインを閉じる・後片付け {#close}
- **マージ済みの子ペインを閉じると**、作業がすべてマージ済みで未コミットの変更が残っていなければ、アプリがworktreeとブランチを片付け、その子はサイドバーから消えます。ブランチはコミットがすべて親のブランチに入っているときだけ削除し、リモートにプッシュしたブランチには触れません。条件に合わなければペインだけが閉じ、worktreeは残り、カードも残って何が残ったかを知らせます。
- **片付けが途中で止まると**(ほかのプログラムがファイルを開いている場合など)、何が残ったかを知らせます。残りはカードの{{ui:delegation.card.discard}}ボタンで削除します。
- **マージする前に子ペインを閉じると**、アプリではもうマージできません。カードには破棄だけが残り、ブランチとworktreeは破棄するまでそのまま残ります。
- **開いている子がある親のペインを閉じると**、デスクトップアプリはまず確認します({{ui:delegation.parentClose.title}})。閉じるのは親のペインだけで、子は作業を続けます。
- 親ペインが閉じられた子は、サイドバーの{{ui:delegation.tree.parentClosed}}の項目の下にカードとして残ります。その子の通知はカードに保留されて件数が表示され、追加の指示はもう受け取りません。
- 開いている子がある、または片付けていない子のworktreeが残っているワークスペースは削除できません。
- {{platform:windows}} 子のworktreeの中にジャンクションやシンボリックリンク(リンクで作った`node_modules`など)があると、マージ済みの子ペインを閉じてもアプリはworktreeを片付けずに残します。リンクをたどってリンク先のフォルダーまで消してしまわないためです。この場合はカードの{{ui:delegation.card.discard}}ボタンで削除します。破棄はリンクそのものだけを先に外し、リンク先のフォルダーには触れません。

![[delegation-parent-closed]]

## 通知と保留 {#notices}
Claudeに任せた子がレポートしたときと、開始できなかったときに、親へ通知が一度届きます。親が始めた実行(最初に任せた作業や追加の指示)がレポートなしで終わったときにも届きます。通知は`[Mighty Code notice …]`で始まる短い案内にすぎず、レポートの中身は親が`child_status`で読みます。自分で起動した子は通知を送りません。Antigravityの子が許可されていない操作を自ら拒否して止まった場合、その通知は「レポートなしで終了」ではなく「許可待ち」と伝えます。親は`child_status`の`permission`で、拒否された操作、そのときの権限、今の権限を確認できます。子のペインのカードで許可するか権限を変えたあと、親が追加の指示を送ると作業を続けます。

- 親がClaudeで実行中なら、通知はその実行にそのまま届き、親のMighty表示にオレンジ色の{{ui:graph.block.delegationNotice}}ブロックとして表示されます。親が応答を終えたあとに届いた通知も同じブロックで表示され、それに対するClaudeの応答は親のリクエストの結果には続かず、独立した{{ui:graph.block.delegationNotice}}の図として開きます。実行中のCodexの親は、その実行が正常に終わったあと、次の実行として受け取ります。
- 親がアプリを開いたあとに実行を正常に終えて待機しているなら、通知が次の実行を始めます。
- それ以外では通知は保留されます。停止のあと、エラーのあと、アプリを開き直したあと、CLIの更新中などです。すでに保留された項目があると、新しい通知もその後ろに保留され、順番が守られます。

保留された通知は、親の入力欄の上にあるキューのいちばん上に、ピンの印が付いた行として表示されます。この行には削除ボタンがなく、ふつうのキューのリクエストと違って、停止してもアプリを開き直しても残ります。

![[delegation-held]]

- 次に何かを送ると、保留された項目がすべて、古い順に、あなたの文より前に付いて一つの実行で届きます。
- いちばん上の保留行の{{ui:queue.runNow}}ボタンを押すと、保留された項目すべてを一つの実行で、すぐにこのペインへ送ります。ほかの保留行にはボタンがありません。新しいworktreeを開く{{ui:queue.runNow}}は、保留された項目をこのペイン向けに保留したままにします。項目が保留されている間は、本来なら実行中のClaudeにそのまま届けられるリクエストも、それらが送られるまでグレーのままです。
- 通知はアプリを開き直しても、ちょうど一度だけ届きます。保留された行はスマートフォンのキューにも表示され、スマートフォンから送っても一緒に届きます。

## 追加の指示 {#follow-up}
親は`follow_up`ツールで、Claudeに任せた子に追加の指示を2回まで送れます。追加の指示は通知と同じ決まりで子ペインに届き、一つあたり48 KiBまでです。あなたは子ペインの入力欄に直接書けばよく、回数の制限はありません。

## オンとオフ {#enable}
{{platform:mac}} オフにしない限りオンです。設定の{{ui:settings.nav.general}}タブの{{ui:settings.agents.sectionTitle}}で{{ui:settings.delegation.toggle}}を切り替えます。アプリを開き直さなくても、次に始まる実行から反映されます。同じスイッチがdefaultsキー`delegation.enabled`なので、ターミナルで次のコマンドを実行してもオフにでき、`defaults delete dev.mightycode.native delegation.enabled`でオンに戻ります:

```sh
defaults write dev.mightycode.native delegation.enabled -bool false
```

{{platform:mac}} 以前のバージョンはこのキーを設定したときだけオンになり、オフにするには`defaults delete …`を使っていました。今はそうするとオンのままになるので、オフのままにするには設定で{{ui:settings.delegation.toggle}}をオフにしてください。

{{platform:windows}} オフにしない限りオンです。設定の{{ui:settings.nav.general}}タブの{{ui:settings.agents.sectionTitle}}で{{ui:settings.delegation.toggle}}を切り替えます。アプリを開き直さなくても、次に始まる実行から反映されます。同じスイッチが`HKEY_CURRENT_USER\Software\MightyCode`の下の`delegation.enabled`の値(REG_DWORD)で、0ならオフ、値がないかほかの値ならオンです。そのため、コマンドプロンプトまたはPowerShellで次のコマンドを実行してもオフにでき、`reg delete "HKCU\Software\MightyCode" /v delegation.enabled /f`でオンに戻ります:

```
reg add "HKCU\Software\MightyCode" /v delegation.enabled /t REG_DWORD /d 0 /f
```

{{platform:windows}} 以前のバージョンは、その値を1にしたときだけオンでした。そのときの1が残っていれば、オンのままです。

- オンにすると、ClaudeかCodexのペインで新しい実行を始めるたびに委任ツールが付きます。すでに動いている実行には付きません。
- オフにすると外れるのはツールだけで、{{kbd:⌘Enter}}は{{kbd:Enter}}と同じようにリクエストをキューに入れます。既存の子ペイン、カード、後片付けはそのまま動きます。

## 上限と対応範囲 {#limits}
| 項目 | 上限 |
|---|---|
| 一つの親が開いておける子 | 自分で起動した子と`delegate`の子は制限なし、比較実行で4つ |
| 委任の深さ | 一段(子はさらに子を作れない) |
| 一つの子への追加の指示(`follow_up`) | 2回、一つあたり48 KiB |
| 任せる作業(TASK.md、自分で起動したリクエスト) | 64 KiB |
| 必要なディスクの空き | 10 GB |

- 子は親と同じエージェントで実行され、別のエージェントでも実行されます([CodexとAntigravity](#agents))。ClaudeとCodexのペインはdelegateツールでも子を作り、Antigravityのペインはツールなしで{{kbd:⌘Enter}}、{{ui:queue.worktree}}ボタン、{{ui:composer.busySend.title}}、{{ui:queue.runNow}}でだけ作ります([CodexとAntigravity](#agents))。
- MacアプリもWindowsアプリも初期状態でオンで、設定にスイッチがあります([オンとオフ](#enable))。スマートフォンに新しい画面はなく、保留された行はスマートフォンのキューにも表示されます。
