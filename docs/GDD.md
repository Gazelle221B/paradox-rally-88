# PARADOX RALLY 88 — Game Design Document

**Version:** 0.3 · **Updated:** 2026-12-23 · [Features](#feature-index) · [Decisions](#decisions) · [Change log](#change-log)

## Summary

過去の自分を「連ねて歌わせる」か「弾いて燃料にする」かを選びながら、時速88マイルで時代を跳ぶ、5周・約5分のレースゲームです。1周は1曲の形をしています。過去の自分の後ろに付くたびに歌が増え、3台で相棒が窓から乗り出して熱唱します。最終コーナーを抜けて88マイルに届くと、列ごと次の時代へ跳びます。勝敗は5周の合計タイムだけで決まります。

| | |
|---|---|
| ジャンルとカメラ | アーケードのレース。後方追従 |
| 対象 | アーケードのレースを少し遊んだことがある人 |
| 動く場所と操作 | ブラウザが本番、Windows 版も同じコードから作れるようにする。キーボードとパッド。スマホは 1.0 に入れない |
| 1回の長さ | 5周で約5分。10分で2レース |
| 作り | Rust + wgpu。Yoibi の土台([開発指針](development-guidelines.md)) |
| 規模 | 1人とAIで作り、無料で GDM World に載せる |
| 見た目の目標 | Asphalt、Need for Speed の写実さ。相棒だけアニメ調 |

## Pillars

1. **過去の自分は、楽器であり燃料。** きれいに走った周は次の自分を助け、ミスした周は弾かれてニトロになる。タイムを競うゴースト戦と、リアルタイム対戦は作らない。
2. **走りが曲を鳴らす。** 走りの結果が次の拍で音と絵になる。拍に合わせて押す判定は作らない。どの曲でも有利不利を出さない。
3. **いちばんの山は、88マイルで跳ぶ瞬間。** 緊張を最終コーナー1つに集め、直線の終わりでやっと届く速さにする。長いコースと、届かなかった人の足止めは捨てる。
4. **説明なしで笑える。** 何もしなくても連結して歌い出す。相棒が傷つく笑いは作らない。
5. **1人とAIで7時代を作り切る。** コースの骨格は1本で、時代は着せ替え。買った素材を軸にし、時代は順に足す。

## Core loop

```
ゲートを出る → 過去の自分が前に現れる → 連ねる / 弾く / 見送る → 最終コーナー → 88マイルで次の時代へ → 今の走りが次の過去になる
```

- **数秒:** [走り](features/driving/design.md)、[トレイン](features/train/design.md)、[スマッシュとニトロ](features/smash-nitro/design.md)
- **約1分(1周):** [ワープ](features/warp/design.md)、[相棒の乗り出し](features/companion/design.md)、[曲の切り替え](features/music/design.md)
- **1レースと、その後:** [記録、解放、貯まっていく過去の走り](features/modes/design.md)

| 過去車への手 | 得るもの | 負うもの |
|---|---|---|
| 連ねる(何もしなければこうなる) | 歌、速さ、少しずつ貯まるニトロ | 相手のラインに縛られる |
| 弾く(ニトロで狙って当てる) | 今すぐ、ニトロ1本ぶんの速さ | その過去車の歌が消える。先に1本払うので、ゲージは貯まらない |
| 見送る | 自分のライン | 何ももらえない。過去車は少しあとに、また現れる |

狙いは「良い過去は連ね、悪い過去は弾く」です。[収支の検算](balance.md)で言えるのは、比べた範囲(代償0%、36の作戦と6つのニトロの使い方)で、関わらない走りが最も遅いこと、最も速い組が「全部連ねる」と「1台だけ弾いて残りを連ねる」であること、届いてすぐ消える過去(ミスが早い過去)は連ねても何ももらえないこと、までです。良い過去を連ねるか弾くかは、相手のラインに合わせる代償しだいで入れ替わり、計算では決着していません。M1 で測って合わせます。

## Feature index

| Feature | Status | Scope | Summary | Docs |
|---|---|---|---|---|
| 走り | designed | MVP | 5つの操作。時代ごとの横と縦のグリップ。補助3段階。計算の順序 | [design](features/driving/design.md) |
| 過去車 | designed | MVP | 毎周4台。1周目は先客が走る。記録からはラインと出来を使う。1台ごとに位置と状態を持ち、決まった地点で届く | [design](features/past-cars/design.md) |
| トレイン(連結) | designed | MVP | 後ろに付くと列になり、増えるほど歌と速さが伸び、ゲージが貯まる | [design](features/train/design.md) |
| スマッシュとニトロ | designed | MVP | ニトロで狙って当て、過去車1台を今すぐの1本に替える | [design](features/smash-nitro/design.md) |
| ワープ | designed | MVP | 88マイルで次の時代へ。届かなければグリッチ着地 | [design](features/warp/design.md) |
| 相棒の乗り出し | designed | MVP | 3台で窓から乗り出して熱唱。相棒は傷つかない | [design](features/companion/design.md) |
| 音楽の反応 | designed | MVP | 連結数で歌が変わる。曲はトンネルで DJ のようにつなぐ | [design](features/music/design.md) |
| コース | designed | MVP | 骨格1本、9コーナー、立体交差。時代は着せ替え | [design](features/course/design.md) |
| クラッシュと残骸 | designed | MVP | 時間の損は数秒で終わる。ぶつかった場所には、次の周から残骸が残る | [design](features/crash-wreck/design.md) |
| カメラと画面表示 | designed | MVP | 速度は下中央。配置は全時代で同じ。光を弱める設定 | [design](features/camera-hud/design.md) |
| 車3台 | designed | MVP は1台、1.0 で3台 | つり合い、曲がる、頑丈。実在の車名とエンブレムは出さない | [design](features/cars/design.md) |
| モードと続ける理由 | designed | MVP はアーケードのみ | 記録は合計タイム。デイリー・カオス、1周練習、解放、称号 | [design](features/modes/design.md) |
| 走行データと公平さ | designed | MVP は保存のみ | 手元に保存し、1.0 からファイルで渡す | [design](features/run-data/design.md) |

## Milestones

完了条件の全文は[範囲と完了条件](scope.md)にあります。

1. **M0 走り:** 灰色のコースと箱の車 · 完了: 普通に走れば88に届き、最終コーナーで失敗すると届かない(補助なしの3つの条件で確かめる)。復帰が近道にならない
2. **M1 過去車:** 連結とスマッシュ · 完了: 初めての人が1レース目に3台連結へ入る(5人中4人)。1回目の Fun Test。連ねると弾くのつり合いに要る値を測る
3. **M2 音:** 4つに分けた曲 · 完了: 連結数が変わってから、最初の音の反応まで1拍以内
4. **M3 相棒:** 乗り出し · 完了: 3台で乗り出し、クラッシュの瞬間は車内にいる
5. **M3.5 画質:** 80年代の最終直線 · 完了: ブラウザで 60 fps。1時代に何週かかるかを測る
6. **M4 ワープ:** 2時代をつなぐ · 完了: 出口とドロップのずれが1フレーム以内。2回目の Fun Test
7. **M5 判断:** Fun Test の3問で続けるかを決める
8. **1.0:** 5時代、3台、持ち込みの VRM、デイリー・カオス。そのあと 1.1 で近世、1.2 で近未来

## Decisions

却下した案と理由は[決定の詳細](decisions.md)にあります。日付はすべて 2026-12-23 です。「ユーザー決定」は、ユーザーが答えを出したものです(確認待ちだった5件と、音楽の追加)。

| ID | Decision | Affects |
|---|---|---|
| D-001 | 目的は総タイム1つ。演技の点は順位に使わない | [モード](features/modes/design.md) |
| D-002 | 既定の動きは連結。スマッシュはニトロで起こす(当たる条件は → D-032 に置き換え) | [トレイン](features/train/design.md)、[スマッシュ](features/smash-nitro/design.md) |
| D-003 | → D-033 に置き換え(過去車1台がニトロ1本ぶんのエネルギーを持つ。弾くと割増しで戻る) | [スマッシュ](features/smash-nitro/design.md) |
| D-004 | スリップストリームは3台目で大きく伸ばす | [トレイン](features/train/design.md) |
| D-005 | 過去車は毎周4台。1周目から先客がいる | [過去車](features/past-cars/design.md) |
| D-006 | 数えるのは、前に連結している過去車だけ | [トレイン](features/train/design.md) |
| D-007 | 過去車の速さは記録を使わない(動き方は → D-032 に置き換え) | [過去車](features/past-cars/design.md) |
| D-008 | 過去車はプレイヤーとだけ干渉する | [過去車](features/past-cars/design.md) |
| D-009 | 周回は5で固定。88未達でも次の時代へ進む(ユーザー決定) | [ワープ](features/warp/design.md) |
| D-010 | トンネルは計測外。時間に効く入力は無い | [ワープ](features/warp/design.md) |
| D-011 | ニトロは3本まで。拍に合わせるボーナスは無い | [スマッシュ](features/smash-nitro/design.md) |
| D-012 | → D-031 に置き換え(88マイルは、最終直線でやっと届く速さ。1周は約1.43 km) | [コース](features/course/design.md) |
| D-013 | コースは1本。バサースト型の筋書きに、立体交差とすり鉢を足す | [コース](features/course/design.md) |
| D-014 | すり鉢から出口直線までは、どの時代でも硬い路面 | [コース](features/course/design.md)、[走り](features/driving/design.md) |
| D-015 | グリップを横と縦に分ける | [走り](features/driving/design.md) |
| D-016 | 1周目は80年代、最終周は超未来、間は乱数 | [ワープ](features/warp/design.md) |
| D-017 | 手本の都市は時代ごとに1つ(ユーザー決定) | [コース](features/course/design.md) |
| D-018 | 3台の最高速と加速は同じ。差は横グリップと頑丈さ | [車3台](features/cars/design.md) |
| D-019 | キーボードが基準。補助は3段階 | [走り](features/driving/design.md) |
| D-020 | 相棒は傷つかない。声が無くても成り立つ | [相棒](features/companion/design.md) |
| D-021 | 歌の段階と曲は勝敗に効かない | [音楽](features/music/design.md) |
| D-022 | リアルタイム対戦は作らない | [モード](features/modes/design.md) |
| D-023 | 続ける理由は、自分の過去が貯まること | [モード](features/modes/design.md) |
| D-024 | MVP は2時代、1.0 は5時代、更新で7時代にする(ユーザー決定) | [範囲](scope.md) |
| D-025 | Fun Test は企画書の3問で判断する | [範囲](scope.md) |
| D-026 | 相棒は「LIVE」の小窓でも見せる。明滅は毎秒3回未満 | [カメラ](features/camera-hud/design.md) |
| D-027 | 走りの共有はファイルが先、mistlib は後 | [走行データ](features/run-data/design.md) |
| D-028 | 3DGS のワープ演出は 1.0 に入れない | [ワープ](features/warp/design.md) |
| D-029 | 残骸は自分の激突だけ(1.0 では、友だちの事故の場所を別に2つまで)。当たると砕けて消える | [クラッシュ](features/crash-wreck/design.md) |
| D-030 | 曲の作りと DJ のつなぎは開発指針の案を使う | [音楽](features/music/design.md) |
| D-031 | 88の判定は 88.0 mph 以上。素の最高速は 100 mph、最終直線は 180 m | [コース](features/course/design.md)、[ワープ](features/warp/design.md)、[走り](features/driving/design.md) |
| D-032 | 過去車は1つの式で動く(位置の式は → D-042 に置き換え)。スマッシュは、ニトロで狙った過去車に当たったときだけ | [過去車](features/past-cars/design.md)、[スマッシュ](features/smash-nitro/design.md) |
| D-033 | 弾くと、残りのエネルギーがそのまま戻る(#3 だけ1.25倍)。ゲージを貯めるのは連結 | [スマッシュ](features/smash-nitro/design.md)、[トレイン](features/train/design.md) |
| D-034 | ミスありの過去車は、一度届いたあと、記録でミスした地点に着くと消える | [過去車](features/past-cars/design.md) |
| D-035 | 記録の物差しは合計タイム1つ。比べるのは、時代の並びが同じレースどうし | [モード](features/modes/design.md) |
| D-036 | 同じ回に起きたことの処理順、周が成り立つ条件、復帰の決まり(戻ったときの速度は → D-043 に置き換え) | [走り](features/driving/design.md)、[クラッシュ](features/crash-wreck/design.md) |
| D-037 | 予告は秒で決める。拍へ寄せるのは音と身振りだけ | [相棒](features/companion/design.md)、[音楽](features/music/design.md) |
| D-038 | 4時代に減らすときの並びと、読めない時代の扱い | [ワープ](features/warp/design.md)、[範囲](scope.md) |
| D-039 | 実在の車名とエンブレムを出さない。車の形を変える手は、出来上がりを見て決める(ユーザー決定) | [車3台](features/cars/design.md) |
| D-040 | 題名は PARADOX RALLY 88。商標とぶつかったら変える。副題は足さない(ユーザー決定) | [範囲](scope.md) |
| D-041 | 2000年代の4ジャンルをすべて使う。走行以外の画面にも曲を流す(ユーザー決定) | [音楽](features/music/design.md) |
| D-042 | 過去車は1台ごとに位置と状態を持つ。車間は 12 m で固定。1回の計算は11段 | [過去車](features/past-cars/design.md)、[走り](features/driving/design.md)、[トレイン](features/train/design.md)、[スマッシュ](features/smash-nitro/design.md) |
| D-043 | 事故から戻ったときの速度は、30 mph と「進んだ距離の最大を最後に更新した回の速度」の小さいほう | [クラッシュ](features/crash-wreck/design.md)、[走り](features/driving/design.md) |
| D-044 | OVERDRIVE を、計算の上の状態と、拍に合わせる演出に分ける | [トレイン](features/train/design.md)、[相棒](features/companion/design.md)、[音楽](features/music/design.md) |
| D-045 | 保存する走りを、ゴースト用と先客用に分ける。デイリー・カオスに、友だちの走りと事故の場所を使わない | [走行データ](features/run-data/design.md)、[モード](features/modes/design.md) |

## Open questions

0.1 で確認待ちだった5件は決まりました(D-009、D-017、D-024、D-039、D-040)。

- **まだ決めない:** 相棒の声。差し込み口だけ用意する。
- **後で決める:** 車の形を変えるか(1.0 の完成が見えた段階で、出来上がりを見て決める。D-039)。題名を変えるか(公開前に商標を調べてから。D-040)。
- **測って決める:** 連ねると弾くのつり合い(M1。[収支の検算](balance.md#m1-で測ること))。1.0 を5時代のまま出せるか(M3.5 で1時代の週数を測る)。
- **危険:** いちばん大きいのは、連結が退屈か難しすぎるかに倒れること。次が、連ねると弾くのつり合いが、代償の値しだいで逆になること。どちらも M1 で測る。ほかは[心配な点と確かめ方](risks.md)。

## Change log

**0.3 (2026-12-23):** 2回目のレビューで見つかった、規則と計算の食い違いを直した。過去車を「1台ごとに位置と状態を持つ」形にまとめ、1回の計算の順序を11段にした(D-042)。事故から戻ったときの速度(D-043)、OVERDRIVE の状態と演出(D-044)、保存する走りの種類(D-045)を決めた。検算を、この決まりどおりの毎秒60回の計算に書き直した(全部連結 +6.09秒、全部弾く +4.10秒、入れ替わり点 約1.2%)。結論を、比べた範囲に限って書き直した。M0 で88を確かめる条件を、補助なし・過去車なし・ニトロを焚く位置を決めた形にした。

**0.2 (2026-12-23):** レビューで見つかった食い違いを直した。88の判定と最高速(D-031)、過去車の動きとスマッシュの条件(D-032〜D-034)、記録の物差し(D-035)、処理の順序と復帰(D-036)、予告(D-037)、時代を減らすとき(D-038)。収支を規則どおりに数え直し、言えることと測ることを分けた。確認待ちの5件が決まり(D-039、D-040 を追加)、音楽に4ジャンルと画面の曲を足した(D-041)。

**0.1 (2026-12-23):** 初版。13機能を設計し、D-001〜D-030 を記録。
