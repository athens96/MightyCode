---
title: モバイルリモート
order: 10
section: phone
---
スマートフォンアプリを使うと、外出先からでもMacやWindows PCのMighty Codeを確認して操作できます。作業の状態を確認し、リクエストを送信し、許可や質問に答えます。

コンピュータとスマートフォンはリレーサーバー経由で接続されます。標準のリレーがアプリに組み込まれているので、別に用意するものはありません。内容はエンドツーエンドで暗号化されるため、リレーは内容を見ることができません。ルーターのポートを開けたり、VPNを使ったりする必要はありません。Tailscale を使っていれば、[リレーを通さず直接](#direct)接続することもできます。

## スマートフォンアプリを入手する {#get-app}
[ダウンロードページ](https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/index.html)からAndroidアプリ(APK)をダウンロードしてインストールします。

小さな修正はアプリが自分で受け取ります。アプリを開いたときに新しいバージョンをダウンロードすると、{{ui:phone.tabs.hosts}}タブの上に案内が出ます。**{{ui:phone.bundleUpdate.restart}}**を押すか、次にアプリを開いたときに適用されます。アプリの基本部分(権限、通知、音声などの機能)が変わるバージョンは、これまでどおりダウンロードページからAPKを入れ直してください。

## 接続する {#pair}
コンピュータで:
1. {{ui:menu.settings}} → {{ui:settings.remote.navTitle}} → {{ui:settings.remote.phoneTab}}タブを開きます。
2. {{ui:settings.mobileRemote.allowToggle}}をオンにします。Windowsでは{{ui:windows.mobile.allow}}です。横に接続状態が表示され、リレーへの接続中のまま止まっているときは{{ui:settings.mobileRemote.reconnectButton}}ボタンをクリックします。
3. {{ui:windows.mobile.pairingTitle}}にQRコードと3つの手順の案内が表示されます。

スマートフォンで:
1. スマートフォンアプリを開き、{{ui:phone.tabs.hosts}}タブの{{ui:phone.hosts.addHost}}をタップします。初めて開いたときは、先に接続の案内が表示されます。
2. {{ui:phone.pair.mode.qr}}でコンピュータのQRコードを読み取ります。カメラを使えない場合は、コンピュータで{{ui:settings.mobileRemote.copyLinkButton}}ボタンをクリックしてリンクを送り、{{ui:phone.pair.mode.manual}}に入力します。リンクにはキーが含まれるため秘密としてコピーされ、1分後にクリップボードから消去されます。
3. {{ui:phone.pair.connect}}をタップすると、コンピュータに「新しいデバイスの接続要求」ウインドウと通知が表示され、スマートフォンにはコンピュータで許可するよう案内が表示されます。コンピュータで{{ui:settings.mobileRemote.approval.allow}}をクリックすると接続され、{{ui:settings.mobileRemote.connectedDevicesTitle}}にそのスマートフォンが表示されます。60秒以内に許可しないか{{ui:settings.mobileRemote.approval.refuse}}を押すと接続されません（既定のボタンは拒否です）。自分でペアリングしているスマートフォンでなければ許可しないでください。

QRコードの横には{{ui:settings.mobileRemote.hostIdLabel}}と{{ui:settings.mobileRemote.keyLabel}}があります。キーは表示ボタンをクリックすると見えます。QRコード、リンク、キーは一度だけ使えるペアリングコードです。画面に表示されている間は使え、画面を閉じると10分後に期限切れになり、デバイスが1台接続されるか拒否されると新しいコードに変わります。接続済みのデバイスはデバイストークンで接続するため、改めて許可を求められません。

{{ui:windows.mobile.connectionTitle}}には接続方法が2つあります。
- {{ui:windows.mobile.relayTitle}}: 標準の方法です。特にすることはありません。
- {{ui:mobileRemote.direct.toggle}}: ポートを決めて適用し、その下に状態が表示されます。[Tailscale で直接接続する](#direct)を参照してください。

![[settings-mobile]]

接続したスマートフォンと[ペアリングしたコンピュータ](remote.md#pair)は{{ui:settings.mobileRemote.connectedDevicesTitle}}に1行ずつ表示され、コンピュータはコンピュータのアイコンで区別されます（アプリを再起動しても保たれます）。この一覧は、デバイスが1つでもあればスマートフォン接続のスイッチがオフでも表示されます。デバイスを使わなくなったら、その行の{{ui:settings.mobileRemote.revokeRowButton}}ボタンをクリックします。そのデバイスだけが解除され、ほかのスマートフォンとコンピュータは接続されたままです。このとき画面のペアリングコードも新しくなります。接続済みのスマートフォンをQRコードでもう一度接続すると新しいデバイスと同じく許可を求められ（同じデバイスを置き換えると表示されます）、許可すると以前の接続は使えなくなります。

> [!warning]
> {{ui:settings.mobileRemote.regenerateKeyButton}}をクリックすると、接続済みのスマートフォンとペアリングしたコンピュータがすべて解除され、このコンピュータのリレーIDと暗号キーも作り直されるため、すべてのデバイスを新しいQRコードかリンクで接続し直す必要があります。誰かが許可なく接続したときや、デバイスをなくしたときに使ってください。

## スマートフォンに表示するワークスペース {#workspaces}
{{ui:settings.remote.phoneTab}} タブの {{ui:settings.mobileRemote.workspacesTitle}} で、ペアリングしたスマートフォンにこのコンピュータのどのワークスペースを表示するかを選びます。
- {{ui:settings.mobileRemote.workspacesAll}}: 既定値です。このコンピュータのワークスペースをすべて表示し、そのペイン、ファイル (`.env` のようなファイルも)、実行を開けます。
- {{ui:settings.mobileRemote.workspacesShared}}: [{{ui:settings.remote.shareTitle}}](remote.md#share) で今共有しているワークスペースだけが表示されます。共有をオフにするとワークスペースは一つも表示されず、ほかのワークスペースのペイン・ファイル・作業マップを開いたりリクエストを送ったりできず、そのペインの通知も届きません。

変更はスマートフォンの次のリクエストから適用され、接続は切れません。

## Tailscale で直接接続する {#direct}
Mac とスマートフォンが同じ [Tailscale](https://tailscale.com) ネットワークにあれば、スマートフォンはリレーを通さず Mac に直接接続します。ペアリングも暗号化もそのままで、Mac に直接届かないときは自動でリレーを使います。

1. Mac とスマートフォンで Tailscale をオンにし、同じアカウントでログインします。
2. コンピュータの {{ui:settings.remote.phoneTab}} タブで {{ui:mobileRemote.direct.toggle}} がオンになっていることを確かめます(初期設定でオンです)。その下の行に Tailscale のアドレスが出ていれば準備完了です。{{ui:mobileRemote.direct.status.notFound}} と出ていれば、Mac の Tailscale がオフです。
3. すでにペアリングしたスマートフォンはペアリングし直す必要はありません。次に接続したときに Mac がアドレスを伝えます。

スマートフォンの {{ui:phone.tabs.hosts}} タブで、Mac のカードに {{ui:phone.direct.route.direct}} または {{ui:phone.direct.route.relay}} と表示されます。

Windows PC でも同じです。ただし接続が遮断されないよう、Windows ファイアウォールの規則が 1 つ必要です。{{ui:settings.remote.phoneTab}} タブの下の {{ui:settings.remote.firewallTitle}} で {{ui:remote.windows.firewall.add}} ボタンを押し、Windows の管理者の確認を許可してください。この規則は Tailscale のアドレスからこのアプリへの接続だけを許可します。規則があるときは {{ui:remote.windows.firewall.update}} ボタンでいま使っているポートに合わせて直し、{{ui:remote.windows.firewall.remove}} ボタンで削除します。直接接続またはスマートフォンからの接続をオフにすると規則も一緒に削除され（このコンピュータがワークスペースを[共有](remote.md#share)している間は、そのポートに必要なので残ります）、このときも管理者の確認を求められます。これはスマートフォンの直接接続のポートとワークスペース共有のポートを一緒に開く 1 つの規則なので、{{ui:settings.remote.shareTitle}} タブで変更しても同じ規則が変わります（[Windows ファイアウォール](remote.md#firewall)）。

## スマートフォンでできること {#use}
スマートフォンアプリの下には4つのタブがあります。{{ui:phone.tabs.hosts}}タブの{{ui:phone.settings.title}}で{{ui:phone.settings.showBots}}をオンにすると、{{ui:phone.tabs.bots}}タブが加わります。

| タブ | 内容 |
|---|---|
| {{ui:phone.tabs.dashboard}} | {{ui:phone.dashboard.title}}: ペアリングしたすべてのコンピューターの実行中、対応待ち、完了の件数を合計して表示し、その下にコンピューターごとのワークスペースとセッションを順に表示します。セッションを開いて会話を確認し、リクエストを送信します。 |
| {{ui:loop.ui.tab}} | 接続したすべてのコンピューターのループ。対応待ちのループが先頭に来て、タブの数字はその数です。[スマートフォンで見る](loops.md#phone)を参照してください。 |
| {{ui:phone.tabs.alerts}} | 回答が必要な許可・質問と、終わったタスク |
| {{ui:phone.tabs.bots}} | 接続したすべてのコンピューターのボットとその状態、承認待ち、ボットのレポート（{{ui:badge.beta}}）。最初は非表示です。[ボット](#bots)を参照してください。 |
| {{ui:phone.tabs.hosts}} | 接続したコンピュータ(Mac・Windows)と接続状態 |

セッション内では、リクエストの送信と停止、モデル・権限・思考レベルの変更、スラッシュコマンド、ファイルの添付、ワークスペースのファイルの閲覧(読み取り専用)ができます。

タスクが実行中のセッションでは、送信ボタンが{{ui:queue.add}}に変わり、送った内容はそのペインの次のリクエストとしてキューに入ります。実行中のタスクに割り込むことはありません。

コンピューターのアプリが十分に新しいと、キューのリクエストに{{ui:queue.runNow}}ボタンが表示されます。押すと、コンピューターの判断で、コンピューター上の新しいworktreeの子ペインか、このペインでリクエストを実行します。実行できないときのボタンはグレーで、タップすると理由が出ます。スマートフォンからエージェントは選べません。

コンピューターのアプリがキューの編集に対応していると、リクエストごとに{{ui:queue.edit}}と↑・↓ボタンも表示されます。{{ui:queue.edit}}でその場で文を編集し、{{ui:queue.editSave}}で保存します（文を空にすると保存されません）。↑・↓で順番を変えると、コンピューターは新しい順番で実行します。コンピューターがこのペインに保留した行は、編集・移動・削除できません。

{{ui:phone.session.view.blocks}}表示では、終わったリクエストはリクエストと{{ui:phone.blocks.finalResult}}がすぐに表示されます。途中の経過は1行にまとめられ、タップすると開きます。実行中のリクエストはすべてのステップを表示します。

{{ui:phone.blocks.finalResult}}で下線のあるファイル名や画像をタップすると、そのリクエストのファイルをプレビューできます。デスクトップアプリが回答とファイルを紐付けて送信した場合は、{{ui:phone.session.view.log}}でも同じリンクを使えます。確認できないファイルは名前やパスだけが表示されます。外部の画像はリンクをタップしたときだけブラウザで開きます。長い回答を折りたたんでも、隠れた部分のウェブリンクやファイル名が最大5件表示されます。残りは{{ui:phone.blocks.resultMore}}をタップして確認できます。

長い回答が折りたたまれていても、カードの下の{{ui:graph.resultFiles.title}}でファイルを探せます。名前の下にフォルダが表示されます。最初の5件が表示され、下のボタンで残りを開けます。成功したリクエストのファイルが新しいリクエストから優先して保持されます。別のコンピュータのワークスペースや、一覧を送信しない古いバージョンでは表示されません。

デスクトップアプリが変更表示に対応し、このリクエストでソースやMarkdownファイルを編集した場合、プレビュー上部に{{ui:files.changes.show}}と{{ui:files.changes.full}}が表示されます。最初は変更行と変更前後の行番号が表示されます。追加行は緑、削除行は赤です。

デスクトップアプリ（MacとWindows）で[Mightyオーケストレーション](delegation.md)により作られた子ペインは、セッション一覧で親ペインのすぐ下に1段字下げして表示され、右側に{{ui:delegation.child.state.reported}}、{{ui:delegation.child.state.merged}}などの状態が付きます。この情報を送らない古いアプリの子ペインは、通常のペインと同じように一覧に表示されます。子のマージや破棄はスマートフォンからは行えず、デスクトップアプリ（MacまたはWindows）で行います。比較実行の子だけは、下の比較結果からマージや破棄ができます。Antigravityを使うデスクトップアプリ（Mac 0.4.23以降、Windows 0.4.28以降）のGeminiペインはAntigravity（{{ui:badge.beta}}）として、それより古いアプリのペインはGeminiとして表示されます。

自分の worktree で作業するペインは、画面の上に worktree バーが表示されます。PORT の横にはその worktree に割り当てたポート範囲（例: `:41010–41019`）が、その下には実行中の[実行アクション](delegation.md#mighty-yaml)と開発サーバーのアドレスが表示されます。アドレスはコンピューター側のものなので、タップするとコピーだけします。コンピューターが Mighty Code 0.6.0 以降なら、{{ui:phone.worktree.runStart}}・{{ui:phone.worktree.runStop}} ボタンでその実行アクションを携帯から開始・停止できます。コンピューターで承認した `.mighty.yaml` の実行アクションだけが表示され（携帯はコマンドではなく名前だけを送ります）、SSH・リモートのワークスペースでは動かず、開始・停止のたびにコンピューターのそのペインの記録に 1 行残ります。コンピューターが [Tailscale](#direct) にあり、開発サーバーがその Tailscale アドレスでも待ち受けていれば（例: `--host 0.0.0.0` で起動したサーバー）、アドレスが Tailscale のものになり、タップすると携帯のブラウザーで開きます。携帯も同じ Tailscale ネットワークにある必要があります。`localhost` だけで待ち受けるサーバーは外に出さず、これまでどおりアドレスをコピーします。{{ui:git.checks.tab}} ボタンを押すと、デスクトップアプリのチェックタブと同じ内容（コミットしていない変更、PR の状態、CI チェック、未解決のレビュースレッド、残りの作業）を読み取り専用で表示します。マージするときにこのチェックに警告が残っていれば、その一覧を表示してもう一度確認します。{{ui:git.checks.merge.confirm}} を押すとマージします。

[比較実行](delegation.md#compare)を始めたペインには、バーの下に比較実行のカードが表示されます。タップすると {{ui:compare.view.title}} で子ごとのエージェントとモデル、状態、変更したファイル、所要時間、費用、テスト結果を確認でき、報告を終えた子を{{ui:compare.action.merge}}したり、子を{{ui:compare.action.discard}}したりできます。マージした後は、残りの子をまとめて破棄するか確認します（{{ui:compare.rest.title}}）。

デスクトップアプリがあなたを待っていると示したペイン（ターミナルの通知やベル、許可・質問カード、失敗した setup）は、セッション一覧でタイトルの後ろにオレンジの点が付き、{{ui:phone.tabs.dashboard}} タブの件数の下にそのペインの数が一行で表示されます。タップすると最後に示されたペインが開きます。[フォークしたペイン](delegation.md#fork)には元のペインへのリンクが、サンドボックスで実行されるペインには {{ui:sandbox.badge}} バッジとサンドボックスが最後にブロックしたものが表示されます。これらの表示は、それを送るデスクトップアプリ（0.6.0 以降）でのみ表示されます。

## ホーム画面で作業と使用量を確認する {#glance}
コンピューターを接続し、スマートフォンの {{ui:phone.tabs.dashboard}} タブで {{ui:glanceMobile.short}} を開きます。iPhone と Android では、ホーム画面のウィジェット一覧から Mighty Code の中サイズまたは大サイズを追加できます。

- ウィジェットには残りの上限と作業が表示されます。Android では {{ui:phone.settings.title}} → {{ui:glanceMobile.widget}} → {{ui:glanceMobile.layout}} で {{ui:glanceMobile.layoutLimits}}、{{ui:glanceMobile.layoutRings}}、{{ui:glanceMobile.layoutTasks}} から選べます。
- ウィジェットのどこをタップしたかで、アプリの{{ui:glanceMobile.nowTitle}}画面で開く場所が変わります。作業をタップするとその作業のシートが、{{ui:glanceMobile.answer}}をタップすると返信を書くシートが、上限をタップすると{{ui:glanceMobile.limitsTitle}}が開きます。承認と質問はシートでそのまま回答できます。プランの承認など会話画面が必要な依頼は{{ui:glanceMobile.openTask}}で開きます。アプリは作業を開く前に状態と権限を確認し直します。
- {{ui:glanceMobile.nowTitle}}画面には上から、パソコン、回答が必要な作業、{{ui:glanceMobile.limitsTitle}}、実行中の作業が並び、今日の使用量は一番下の{{ui:glanceMobile.usageMore}}で見られます。今日の使用量は、パソコンの日付とタイムゾーンが同じときだけ合計します。アカウントの上限は、各パソコンの{{ui:settings.remote.phoneTab}}で共有をオンにしてください。同じアカウントを複数のパソコンで使うと、それぞれに同じ上限が表示されることがあります。
- ウィジェットには最後に確認した内容が表示されます。Android ではウィジェット右上の ↻ をタップすると、アプリを開かずにパソコンに問い合わせて更新します。15 分たつと時刻がオレンジ色になり、1 時間たつと作業が非表示になります。アプリでは{{ui:glanceMobile.nowTitle}}画面の ↻ をタップするか、下に引いて更新してください。

初期設定では名前は非表示です。スマートフォンの {{ui:phone.settings.title}} → {{ui:glanceMobile.widget}} で {{ui:glanceMobile.showNames}} をオンにすると、作業の行のタイトルにその作業がしていること（依頼のタイトルやループのタイトル）を表示し、自分で付けた作業名・ボット名・ワークスペース名とコンピューター名はその下の行に表示します。パス、アドレス、秘密情報のように見える文字列は表示されず、代わりに名前がタイトルになります。

## ボット {#bots}

Android の共有メニューからリンク、テキスト、写真、PDF を Mighty Code に渡し、接続先とボットを確認して送信します。ボット詳細で予定とトリガーを切り替えられます。リポジトリ定義のジョブは読み取り専用です。

{{ui:phone.tabs.bots}} タブは、デスクトップアプリの[ボットタブ](agent-pane.md#bots)をスマートフォンで見る {{ui:badge.beta}} 機能です。接続したコンピューターをすべて一つの画面に表示し、複数あるときはコンピューター名ごとに分けて表示します。ボットはまだベータのため、このタブは最初は非表示です。{{ui:phone.tabs.hosts}}タブの{{ui:phone.settings.title}}で{{ui:phone.settings.showBots}}をオンにするとタブバーに表示されます。非表示の間も、ボットの通知をタップするとこの画面が開きます。

- 上部の {{ui:automation.approvals.title}} には、[ポリシー](agent-pane.md#bots)があなたの承認を待たせているトリガーの処理が並びます。イベント、{{ui:automation.approvals.rule}}、{{ui:automation.approvals.what}}、{{ui:automation.approvals.when}} が表示され、{{ui:automation.approvals.run}} はもう一度確認してからコンピューターで実行し、{{ui:automation.approvals.skip}} はすぐにスキップします。承認はアプリの中でだけ行います。この通知にはボタンがないので、ロック中のスマートフォンから承認されることはありません。
- その下に {{ui:bot.sidebar.otherBots}}、{{ui:bot.sidebar.workspaceBots}} の順でボットが並び、グループごとに待っているボットが一番上に来ます。各行には状態の点と言葉（{{ui:bot.sidebar.state.needsYou}}、{{ui:bot.sidebar.state.working}}、{{ui:bot.sidebar.state.idle}}、{{ui:bot.sidebar.state.asleep}}）、@名前とワークスペース、今していることか次の実行時刻、最後のレポートが表示され、未読のレポートには小さな点が付きます。
- ボットをタップするとそのボットの画面が開きます。{{ui:automation.jobs.runNow}} はそのボットのスケジュールかトリガーを今すぐ実行し（複数あるときは一つ選びます）、{{ui:bot.menu.sleep}}・{{ui:bot.menu.wake}} でスリープさせたり起こしたりし、{{ui:bot.report.open}} でボットのペインを開きます。下にそのボットの最近のレポートが表示されます。
- {{ui:phone.bots.view.reports}} はすべてのボットのレポートを新しい順に表示します。レポートを開くと既読になり、リンク、きっかけ、{{ui:bot.report.rerun}}、{{ui:bot.report.open}} ボタンが表示されます。レポートにはリンクだけが含まれ、ファイルのパスや記録は送られません。
- スマートフォンに表示するワークスペースを共有中のものだけにしている場合は、そのワークスペースのボットとそのレポート、そのトリガーの承認待ちだけが表示されます。
- タブの数字は、承認待ちと待っているボットの数です。
- このタブには同じ機能を持つデスクトップアプリが必要です。デスクトップアプリが古い場合は、デスクトップアプリを更新するよう案内が表示されます。とても古いスマートフォンアプリでペアリングした場合、今すぐ実行・再実行・承認の実行は拒否されるので、ペアリングし直してください。
- **ボットホームとすべて停止**: ボットの画面には直近 7 日と 30 日の指標と最近の実行 5 件が出て、{{ui:botHome.mute}} でそのボットの通知をオフ・オンにできます。ボットタブの上にはコンピューターごとに非常用ボタン {{ui:automation.paused.pauseAndStop}} があります。一度確認すると、そのコンピューターのすべてのボットがスケジュールとトリガーで始まらなくなり、作業中のものも止まります。どのスマートフォンでも使えます。止めている間はバナーと {{ui:automation.paused.resume}} ボタンが出ます。解除できるのは全ワークスペースを表示できる最新のスマートフォンだけで、一部のワークスペースだけを表示するスマートフォンはパソコンで解除します。
- **一度だけの依頼**: ボットが会話で一度だけ確認する依頼（たとえば掲示板に新しい投稿が出たら一度知らせる）を提案すると、そのボットの画面と会話の上にデスクトップと同じ {{ui:botOnce.title}} カードが出ます。どこで何をいつまで確認するかを見て {{ui:botOnce.start}} を押すと始まり、{{ui:botOnce.cancel}} を押すと何も登録しません。提案された期限は {{ui:botOnce.ask.yes}} をオンにして確認します。アドレスや探す言葉など残りの質問や直したい点は会話に書くと、ボットがカードを直してもう一度表示します（{{ui:botOnce.fix}} は会話の入力欄を埋めます）。始めた依頼はボットの画面の {{ui:botOnce.wait.title}} に状態、期限、前回と次回の確認とともに表示され、{{ui:botOnce.wait.cancel}} でその依頼だけを止められます。1日の予算を超えて始められなかった実行には {{ui:phone.bots.usage}} ボタンがあり、今日の利用状況を開きます。

## 許可と質問 {#approvals}
エージェントが許可を求めたり質問したりすると、{{ui:phone.tabs.alerts}}タブに件数が表示されます。
- 権限のリクエスト: {{ui:permission.allow}}または{{ui:permission.deny}}をタップします。
- Antigravityの権限カード: 拒否された操作ごとに種類とコマンド・アドレス・パスが表示されます。{{ui:permission.allowOnce}}、{{ui:antigravity.permission.allowAlways}}、{{ui:antigravity.permission.deny}}から選びます。許可すると同じ会話が続きます([Antigravityの権限カード](approvals.md#antigravity-permission))。ルールで許可できない操作だけのカードでは{{ui:antigravity.permission.deny}}だけが表示され、権限モードを変えるよう案内が出ます。コマンドをつなぐ、パイプやリダイレクトを使う、またはデータを消す可能性があるコマンドがあると、{{ui:antigravity.permission.allowAlways}}は表示されません。ホストが答えを受け付けられないときは、理由とともにカードが残ります。このカードを知らない古いスマートフォンアプリでは、通常の権限リクエストとして表示されます。
- 質問: 答えを選んで{{ui:phone.questionnaire.submit}}をタップします。
- 計画カード: Macと同じボタン({{ui:plan.card.approveAuto}}、{{ui:plan.card.revise}}など)で答えます。

## 通知 {#notifications}
接続したコンピューター（Mac または Windows）で実行が終わったとき、失敗したとき、そして許可の依頼・質問・計画の承認・ログイン切れで対応が必要なときに、スマートフォンへ通知が届きます。今は Android アプリだけが受け取ります。
- 初めてアプリを開いたとき（Android 13 以降）、通知を許可するか一度だけ聞きます。種類ごとにオフにするには、{{ui:phone.tabs.hosts}} タブの {{ui:phone.settings.title}} を開き、{{ui:phone.settings.notifications}} のスイッチを変えます。システム設定でこのアプリの通知がオフのときは、{{ui:phone.settings.title}} でお知らせします。
- 許可の依頼の通知では、その場で {{ui:permission.allow}} か {{ui:permission.deny}} をタップできます。Antigravity のカードは {{ui:permission.allowOnce}}・{{ui:antigravity.permission.allowAlways}}・{{ui:antigravity.permission.deny}} です。コマンドがつながっている、データを消せるなど、一度だけ許可できるカードには {{ui:antigravity.permission.allowAlways}} はありません。質問と計画の通知にはボタンがなく、タップしてアプリで答えます。許可できる操作がひとつもない Antigravity のカードもボタンなしで届くので、タップしてアプリで答えてください。
- ボタンはスマートフォンのロックを解除してからでないと動きません。ロック中に押すと通知が「{{ui:phone.push.outcome.locked}}」に変わり、ボタンは残ります。コンピューターで先に答えていた場合は {{ui:phone.push.outcome.already}} に、答えを送れなかった場合は {{ui:phone.push.outcome.failed}} に変わります。最後の場合は通知をタップして、アプリで答えてください。
- {{ui:phone.settings.liveProgress}} をオンにしておくと、実行中の作業が通知に進行カードとして表示されます。丸の中の数字（例: 3/7）は何番目の段階か、大きい文字は今している段階、小さい文字は作業名です。下のバーは段階の数だけ分かれていて、終わった段階と残りの段階が分かります。カードを広げると、直前に終わった段階、今の段階、次の 2 段階が一覧で表示され、残りは「ほか2段階」のように数で示されます。作業が複数あるとコンピューターごとに 1 つのグループにまとまり、グループを閉じると作業ごとに「作業名 · 3/7 · 段階」が 1 行ずつ表示されます（確認待ちの作業がいちばん上）。Android 16 以降では作業 1 つだけがステータスバーに 3/7 のように表示されます。確認待ちの作業があればその作業、なければ先に表示されていた作業がその場所を使い、そのカードは一覧なしで段階名とバーだけを表示します。
- 進行カードのボタンはアプリを開かなくても動きます。実行中は {{ui:phone.push.action.stop}} と {{ui:phone.push.action.open}} があります。{{ui:phone.push.action.stop}} を押すと「{{ui:phone.push.action.stopPrompt}}」ともう一度聞くので、15 秒以内にもう一度押すと停止します。許可を待っているときは何を聞いているかと {{ui:permission.allow}}・{{ui:permission.deny}} が表示され、ここで答えても許可リクエストの通知に結果が一緒に書かれます。終わると結果の 1 行と変更したファイル、{{ui:phone.push.action.result}} が、失敗すると {{ui:phone.push.action.retry}} が表示されます。{{ui:phone.push.action.retry}} はそのペインに「{{ui:phone.push.retryPrompt}}」を送ります。これらのボタンもロックを解除してからでないと動きません。
- ワークスペースごとに通知をオフにできます。ワークスペース名の横のベルをタップすると、そのワークスペースの通知がオフになり、ベルに斜線が入ります。もう一度タップするとオンに戻ります。最初はすべてオンで、この設定はこのスマートフォンだけのものなので、同じコンピューターに接続したほかのスマートフォンには通常どおり届きます。アプリがまだそのワークスペースを見ていないときや、1日以上コンピューターの一覧を受け取っていないときは、通知が届くことがあります。
- 通知をタップすると、そのセッションが開きます。スマートフォンでそのセッションを表示している間は、そのセッションの通知は届きません。
- トリガーの処理が承認を待っているという通知をタップすると、{{ui:phone.tabs.bots}} タブの {{ui:automation.approvals.title}} が開きます。ペインのないボットレポートの通知は {{ui:phone.bots.view.reports}} を開きます。
- 通知はロック画面では非公開で表示されます。ロック画面で機密性の高い内容を隠す設定にしていると、タイトルと本文は表示されません。
- 通知の内容は、このスマートフォンだけが読めるようにコンピューターが暗号化します。リレーと Google は読めません。通知はリレーを通るので、Tailscale で直接接続していても、コンピューターがインターネットにつながっていれば届きます。
- コンピューターのアプリとスマートフォンのアプリの両方が、この機能のあるバージョンである必要があります。この機能のないコンピューターのアプリは通知を送りません。とても古いスマートフォンアプリでペアリングした場合は、もう一度ペアリングしてください。
- 0.4.58で既定のリレーが新しいサーバーに変わりました。それより前に接続したスマートフォンに通知が届かない場合は、QRコードで一度接続し直してください。
- コンピュータでスマートフォンからの接続をオフにしている間、コンピューターは何も送りません。オンに戻したときも、その間にあったことは知らせません。
- iPhoneアプリ(まだ配布前)では、実行中の作業がロック画面とDynamic Islandに1つのLive Activityとして表示されます。作業が1つなら、今のステップの名前と何番目のステップか、ステップの一覧(直前に終わったステップ、今のステップ、次の2ステップ)、ステップのバー、経過時間が表示されます。作業が複数なら「作業 3件 · 要確認 1」の下に、作業ごとに名前、3/7、小さなバーが1行ずつ3行まで表示され、残りは「他 1件」のように数で示されます。確認を待っている作業はオレンジでいちばん上に来て、Dynamic Islandにもその作業が表示されます。Dynamic Islandを長押しするとステップの一覧が出ます。行か「開く」ボタンをタップするとそのセッションが開きます。終わった作業は結果の行として数分残ってから消えます。Live Activityはアプリを開いているときに始まります。始まったあとは、アプリを閉じてもコンピュータがリレーを通して更新し続けます(リレーとFirebaseのAPNsキーの準備が必要です)。やり取りされる作業の内容は暗号化されているため、リレー、Google、Appleは読めません。しばらく変わらないと「更新なし」と表示されます。{{ui:phone.settings.title}}の{{ui:phone.settings.liveProgress}}でオフにできます(iPhoneの設定でこのアプリのLive Activityを許可しているときだけ表示されます)。
- iPhoneでは、権限リクエストの通知を長押しすると{{ui:permission.allow}}・{{ui:permission.deny}}ボタンが出ます。iOS 17以降ではLive Activityの確認待ちの行にも同じボタンがあります。どちらを押しても、iPhoneがまずロックを解除させてから返事を送り、その場所に「{{ui:phone.push.outcome.allowed}}」のように結果が表示されます。

アプリが止まったときは、止まった場所だけを開発者に送ります。会話・コマンド・パスは送りません。{{ui:phone.settings.title}} で {{ui:phone.settings.crashReports}} をオフにできます。

## リモート画面 {#screen}
スマートフォンからコンピュータの画面を表示し、許可すれば操作できる{{ui:badge.beta}}の機能です。

> [!warning]
> 0.4.58から、画面の表示と操作を一時停止しています(MacとWindowsの両方)。スマートフォンに画面表示のボタンは出ず、コンピュータの設定にも画面表示の項目はありません。スマートフォンごとに決めた許可範囲と権限はそのまま残り、再開すると元に戻ります。

## デスクトップアプリの更新 {#desktop-update}

Mac や Windows のアプリに新しいバージョンがあると、スマートフォンでそのコンピューターのセッション一覧の上に **{{ui:phone.appUpdate.title}}** の帯が表示されます。**{{ui:phone.appUpdate.install}}** を押すと、コンピューターが新しいバージョンをダウンロードしてインストールし、アプリを再起動します。コンピューターの前にいる必要はありません。

- 実行中のリクエストがあるときは、いくつ止まるかを先に尋ね、確認してから進めます。
- 再起動のあいだ接続は少し切れ、自動でつながり直します。
- コンピューターは更新を公式の場所からダウンロードし、署名を確認してからインストールします。スマートフォンは開始を伝えるだけです。
- この機能は 0.4.55 以降のコンピューターで使えます。

## リレーのアドレスを変える {#own-relay}
標準のリレー(Cloudflare)がアプリに組み込まれているので、通常は変える必要はありません。別のリレーを使う必要があるときは、{{ui:settings.remote.phoneTab}}タブのいちばん下にある、たたまれた{{ui:settings.advancedTitle}}を開きます。
- {{ui:settings.mobileRemote.relayLabel}}: リレーのアドレス(`wss://…`)を入力して{{ui:settings.mobileRemote.applyButton}}をクリックします。空欄のままにすると標準のリレーを使います。
- {{ui:settings.mobileRemote.legacyAppsToggle}}: 既定でオフです。オンにすると（警告を確認したあと）、デバイストークンを持たないとても古いスマートフォンアプリが、その下の{{ui:settings.mobileRemote.legacyKeyLabel}}だけで許可なしに接続します。このキーを知っている人は誰でもこのコンピュータをリモート操作できるので、必要なときだけオンにし、使い終わったらオフにしてください。最新のアプリには必要ありません。
