---
title: ループ
order: 7
section: loops
---
ループは、目標と完了の基準を決めておくと、すべての基準に合格するまでアプリがエージェントに作業を任せ、確認し、失敗したものを直させる機能です。確認はエージェントの言葉ではなく、アプリが自分で実行したコマンドの結果で行います。ループはワークスペースに専用のボットを1つ作り、ボットは専用のgit worktreeとブランチで作業するので、使っているペインとは重なりません。合格したらレポートを見て変更をマージします。

> [!note]
> ループは初期状態でオフです。先に[オンにする](#enable)を行ってください。gitリポジトリのワークスペースでのみ開始できます。

## オンにする {#enable}
設定の{{ui:settings.nav.general}}タブ › {{ui:settings.agents.sectionTitle}}で{{ui:loop.host.settings.toggle}}スイッチをオンにします。オンにするとサイドバーに{{ui:loop.ui.tab}}タブが現れ、エージェントペインの{{ui:composer.send.name}}ボタンのメニューに{{ui:loop.ui.sendMenu}}が表示されます。オフにすると両方とも隠れます。

## ひと目でわかる流れ {#overview}
1. {{ui:loop.ui.tab}}タブの{{ui:loop.ui.startButton}}ボタンを押すか、エージェントペインの送信メニューで{{ui:loop.ui.sendMenu}}を選びます。
2. 目標を書き、何ができたら終わりにするか(完了の基準)を選んで{{ui:loop.ui.create.start}}ボタンを押します。
3. ループがボットを作ってworktreeを準備し、基準を一度実行して開始時の状態を記録します。
4. ボットが目標を実装し、ターンが終わるたびにアプリが基準を実行します。失敗した基準があれば、その結果を付けてボットに修正を任せ、もう一度確認します。
5. すべての基準に合格するとループが終わり、{{ui:loop.ui.final.title}}が表示されます。確認してからマージします。

| やりたいこと | 方法 |
|---|---|
| ループを開始する | {{ui:loop.ui.tab}}タブの{{ui:loop.ui.startButton}}ボタン、または送信メニューの{{ui:loop.ui.sendMenu}} |
| このターンが終わったら止める | {{ui:loop.ui.action.pause}}ボタン |
| 止めたループを続ける | {{ui:loop.ui.action.resume}}ボタン |
| 今すぐ止める | {{ui:loop.ui.action.stop}}ボタン |
| 実行中のループに参考情報を残す | {{ui:loop.ui.notes.title}}の欄 |
| 結果を元のブランチに入れる | {{ui:loop.ui.detail.merge}}ボタン |
| 結果を捨てる | {{ui:loop.ui.action.discard}}ボタン |

## ループを開始する {#start}
{{ui:loop.ui.create.title}}シートで次を決めます。

- **{{ui:loop.ui.create.goal}}**: エージェントに終わらせてほしいことを、普段のリクエストのように書きます。
- **完了の基準**: すべて合格して初めて終わる確認コマンドです。ワークスペースに承認済みの`.mighty.yaml`の検証があればそのコマンドが、なければフォルダーで見つかったテスト・型チェック・リント・ビルドのコマンドが提案されます。使うものにチェックを入れ、ないものは{{ui:loop.ui.create.addCommand}}の欄に説明、実行するコマンド、実行する場所を書いて追加します。実行できるコマンドが1つ以上必要です。
- **{{ui:loop.ui.create.where}}**: {{ui:loop.ui.create.workspace}}、{{ui:loop.ui.create.agent}}、{{ui:loop.ui.create.model}}を選びます。worktreeを作れないフォルダー(gitリポジトリでない、ブランチがない)ではループは開始されません。
- **{{ui:loop.ui.create.limits}}**: {{ui:loop.ui.create.maxIterations}}は1〜50(初期値10)で、達するとループが終わります。{{ui:loop.ui.create.maxMinutes}}は1〜1440(初期値360)で、超えても知らせるだけでループは動き続けます。
- **{{ui:loop.ui.create.after}}**: 基準に合格した後に行うことを選びます([合格した後](#after))。

開始を押すと、その時点の基準が固定されます。実行中は基準を変更できません。

## 確認とガード {#checks}
アプリはボットのターンが終わるたびに基準のコマンドを自分で実行し、終了コードが0なら合格とします。テストコマンドなのにテストが1つも実行されなかった場合は失敗です。失敗した基準は、修正を任せる前にもう一度実行し、そこで合格すれば不安定な確認として表示して合格とします。

ガードは、エージェントが基準を簡単にして合格することを防ぎます。テストファイル、テスト実行の設定、基準が呼び出すスクリプトは開始時に固定され、次のいずれかが見つかると{{ui:loop.ui.guard.title}}が表示されて合格になりません。

- {{ui:loop.ui.guard.testsRemoved}}
- {{ui:loop.ui.guard.skipAdded}}
- {{ui:loop.ui.guard.protectedChanged}}
- {{ui:loop.ui.guard.branchChanged}}

開始時にすでにすべての基準に合格している場合は{{ui:loop.ui.criteria.needsNewTest}}と表示されます。このときは、この目標を確認する新しいテストが追加されて初めて合格になります。目標を確認する新しいテストはいつでも追加できます。

ガードは基準を簡単にするよくある方法を見つけますが、すべての方法を見つけられるわけではありません。マージする前に、変更内容を自分で読んでください。

## 進行を見る {#progress}
{{ui:loop.ui.tab}}タブはループを{{ui:loop.ui.group.waiting}}、{{ui:loop.ui.group.running}}、{{ui:loop.ui.group.finished}}に分けて表示します。ループを選ぶと詳細が開きます。

- **{{ui:loop.ui.progress.title}}**: 準備、開始時の検査、作業、確認、判定、改善のどの段階か、いまどの基準を実行しているか、なぜそれをしているかが見えます。
- **反復の記録**: 反復ごとに、送ったリクエスト、エージェントの計画と進行、回答、変更されたファイル、基準ごとの結果が残ります。
- **ボットのペイン**: {{ui:loop.ui.progress.openBot}}ボタンでボットが作業しているペインを開きます。

時間の警告を超えると、長く動いているという表示だけが出ます。ループは止まりません。

## 止める・続ける {#control}
- {{ui:loop.ui.action.pause}}ボタン: 実行中のターンと確認が終わったら止まります。
- {{ui:loop.ui.action.resume}}ボタン: まず今のフォルダーを確認し、失敗した基準があれば修正の反復に進みます。止めている間にボットのペインで自分で直してから続けてもかまいません。
- {{ui:loop.ui.action.stop}}ボタン: すぐに止まります。それまでの変更はworktreeに残ります。

ループが自分で一時停止することもあります。確認コマンドが2回時間切れになったとき、独立判定が3回反対したとき、エージェントの使用上限に達したとき、アプリを終了したときです。理由と次にすることが詳細に書かれており、{{ui:loop.ui.action.resume}}ボタンで続けます。アプリを終了してもループは終わらず、一時停止のまま残ります。

ループは次の場合、合格せずに終わります: 反復回数の上限に達した、同じ失敗が2回続いた、基準のコマンドをこのフォルダーで実行できない、worktreeを準備できなかった。1日の予算は超えても知らせるだけで、ループは止めません。

終わったループの詳細には{{ui:loop.ui.why.title}}カードが出ます。どの基準のどのコマンドが、どのフォルダーでどう失敗したか、出力の末尾、直し方を示します。{{ui:loop.ui.why.restart}}ボタンは同じ目標で新しいループを開きます。Pythonプロジェクトに仮想環境(`.venv`、`venv`)があれば、その中のコマンドで確認し、ボットのworktreeにもその仮想環境をリンクします。リンクした仮想環境はパッケージを元の仮想環境と共有します。ボットが`pip install`でインストール・削除すると元の仮想環境も変わります。ボットがworktreeで`uv sync`や`pip install -e .`を実行し、元の仮想環境のファイルがworktreeを指すようになると、検査の前とループの終了時に元に戻し、ボットのペインに知らせます。検査が実行する仮想環境と`node_modules/.bin`のプログラムは、ループ開始時と比べます。エージェントがそのプログラムを変えたり新しい仮想環境を作ったりすると、それを使う検査は実行せず失敗になります。

> [!tip]
> 実行中のループに伝えたいことがあれば、詳細の{{ui:loop.ui.notes.title}}の欄に書いて{{ui:loop.ui.notes.send}}ボタンを押してください。ループを中断せず、次のターンの参考情報として伝えられます。1つのメモで伝えられるのは500文字までです。

## 合格した後: 改善と独立判定 {#after}
開始するときに{{ui:loop.ui.create.after}}で2つを選べます。

- **{{ui:loop.ui.create.improve}}**: {{ui:loop.ui.lens.security}}、{{ui:loop.ui.lens.correctness}}、{{ui:loop.ui.lens.performance}}、{{ui:loop.ui.lens.ux}}のうち選んだ観点ごとにボットがもう1ターン作業し、すべての基準をもう一度確認します。失敗した場合はその改善だけを元に戻すので、合格した状態は保たれます。
- **{{ui:loop.ui.create.judge}}**: 基準に合格した後、別のエージェントが目標と変更内容を読み取り専用で見て、目標を達成したかを判定します。不足と判定されると、その理由を付けて修正の反復をもう一度行います。{{ui:loop.ui.create.judgeAuto}}の場合、作業したエージェントとは別の会社のエージェントに目標と変更内容(秘密に見える行は伏せます)が送信されることがあります。送信したくない場合は{{ui:loop.ui.create.judgeOff}}を選んでください。
- **{{ui:loop.ui.create.rubric}}**: 判定のときに一緒に確かめる基準を1行に1つずつ書きます(任意)。判定するエージェントが各項目を目標の一部として確かめます。ループの開始時にループの記録に保存されるため作業するボットは変更できず、判定をオフにすると送信しません。

## 結果を見てマージする {#finish}
ループが終わると、{{ui:loop.ui.final.title}}に目標、行ったこと、変わったもの、基準ごとの結果、変更されたファイルが表示されます。{{ui:loop.ui.report.copy}}ボタンは要約をMarkdownでコピーします。

仕上げは3段階です。

1. **{{ui:loop.ui.finish.stepMerge}}**: {{ui:loop.ui.detail.reviewOpen}}ボタンで変更を見て、{{ui:loop.ui.detail.merge}}ボタンでボットのブランチを元のブランチにマージします。マージするまで元のブランチは変わりません。競合した場合はループがそのまま処理を続けます。{{ui:loop.ui.merge.title}}の行に{{ui:loop.ui.merge.stage.resolving}} → {{ui:loop.ui.merge.stage.checking}} → {{ui:loop.ui.merge.stage.repairing}} → {{ui:loop.ui.merge.stage.merging}}の段階が表示されます。ボットが元のブランチの変更を取り込んで競合を解決し、アプリが完了基準をもう一度検査し、失敗した基準はボットが直し、すべて通れば改めて確認せずにマージします。ボットには3回まで任せ、それでも終わらない場合やアプリが再起動した場合は止まった理由を表示します。そのときはボットのペインを確認してから{{ui:loop.ui.detail.mergeAgain}}ボタンでやり直します。
2. **{{ui:loop.ui.finish.stepRelease}}**: マージ後、{{ui:loop.ui.finish.openGit}}、{{ui:loop.ui.finish.openTasks}}、{{ui:loop.ui.finish.openWorkMap}}ボタンでメインプロジェクトの次の作業に進みます。
3. **{{ui:loop.ui.detail.closeLoop}}**: ボットとそのペイン、ボットのworktreeを閉じます。ループとレポートは消えず、ループタブの{{ui:loop.ui.group.completed}}グループに移ります。そこで{{ui:loop.ui.completed.select}}ボタンで消すループを選び、**削除**ボタンでまとめて削除します。順番はマージ → 完了 → 削除です。

結果が不要なら、{{ui:loop.ui.action.discard}}ボタンでマージしていない変更とループ、ボットをまとめて削除します。先に一度確認します。{{ui:loop.ui.action.forget}}は、マージしていない作業があれば削除せずに残します。

## 使用上限に達したとき {#usage-limit}
ボットのエージェントが使用上限に達しても、ループは失敗せず、上限が解除される時刻を表示して一時停止します。設定の{{ui:settings.nav.labs}}タブで{{ui:settings.labs.usageLimitToggle}}スイッチをオンにしていれば、ループごとに{{ui:loop.ui.fallback.toggle}}をオンにして、サインイン済みの別のエージェントに続けさせることができます。この機能は実験的な機能です。

## 別のコンピューターのループ {#remote}
[別のコンピューターに接続](remote.md#mirror)すると、そのコンピューターのループが {{ui:loop.ui.tab}} タブに「リモート · コンピューター名」のグループで表示されます。ループはそのコンピューターで、そのコンピューターのボットと確認で動き、このコンピューターからは見て操作します。
- ループを押すと目標、基準、いまの状態が表示され、{{ui:loop.ui.action.pause}}、{{ui:loop.ui.action.resume}}、{{ui:loop.ui.action.stop}}、メモの送信、マージ、{{ui:loop.ui.action.complete}}ができます。マージはそのコンピューターのリポジトリで行われます。
- ループを始めるときにワークスペースとして「名前 · リモート · コンピューター」を選ぶと、そのコンピューターでループが始まります。エージェントはそのコンピューターでログインしているものである必要があります。
- 接続が切れると、最後に見た状態のまま残り、操作できません。再接続すると続きから追いつきます。
- そのコンピューターが {{ui:settings.remote.allowFullAccess}} をオンにしていないと、表示も操作もできません。ループは基準に書かれたコマンドを実行するためです。オフのときはグループに理由が表示されます。
- 反復ごとの詳しい記録はそのコンピューターで見ます。

## スマートフォンで見る {#phone}
{{platform:phone}} スマートフォンアプリの下の{{ui:loop.ui.tab}}タブに、接続しているコンピューターのループが、状態、いましていること、反復の記録とともに表示されます。一時停止、続行、停止ができます。ループの開始とマージはコンピューターで行います。コンピューターでループがオフの場合は、スマートフォンにも表示されません。 そのコンピューターが[リモートで接続した](remote.md#mirror)別のコンピューターのループも、コンピューター名の札付きで表示されますが、見るだけです。

## コマンドラインと自動化 {#cli}
[mightyコマンド](settings.md#cli)でも操作できます。設定でループがオンになっている必要があります。

```sh
mighty loop start <ペイン> --goal "ログインのテストが通る" --check "test=npm test" --max-iterations 10 --warn-minutes 360
mighty loop status
mighty loop stop <ループid>
mighty loop note <ループid|@ボット> "APIの応答形式が変わりました"
```

ループ作成時に {{ui:loop.ui.create.freshContext}} を選ぶか、コマンドに `--fresh-context` を付けると、最初の依頼から新しい会話を開始します。次の反復には目標、各条件の結果、直前の回答の要約、変更ファイルと未送信のメモを引き継ぎます。既定では同じ会話を続けます。

`mighty loop start`は指定したペインでそのままループを実行します。この場合はボットもworktreeも作らず、そのペインのフォルダーで作業するので、マージするものはありません。

ループが終わったりマージされたりすると、`loop.passed`、`loop.failed`、`loop.stopped`、`loop.paused`、`loop.merged`のイベントが発生します。[スケジュールとトリガー](settings.md#schedules)でこのイベントを受けて、次の作業を続けて実行できます。
