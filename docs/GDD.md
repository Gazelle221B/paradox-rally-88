# PARADOX RALLY 88 — Game Design Document

**Version:** 0.1 · **Updated:** 2026-12-23 · [Features](#feature-index) · [Decisions](#decisions) · [Change log](#change-log)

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
| 連ねる(何もしなければこうなる) | 歌、速さ、少しずつのニトロ | 相手のラインに縛られる |
| 弾く(ニトロで当てる) | 残りのエネルギーを割増しで一度に | その過去車の歌が消える。先にニトロを1本払う |
| 見送る | 自分のライン | 何ももらえない |

良い過去は連ね、悪い過去は弾くのが基本です。どの手もいつも勝つ手にならないことは、[収支の検算](balance.md)で確かめました。実機ではまだ測っていません。

## Feature index

| Feature | Status | Scope | Summary | Docs |
|---|---|---|---|---|
| 走り | designed | MVP | 5つの操作。時代ごとの横と縦のグリップ。補助3段階 | [design](features/driving/design.md) |
| 過去車 | designed | MVP | 毎周4台。1周目は先客が走る。記録からはラインだけを使う | [design](features/past-cars/design.md) |
| トレイン(連結) | designed | MVP | 後ろに付くと列になり、増えるほど歌と速さが伸びる | [design](features/train/design.md) |
| スマッシュとニトロ | designed | MVP | ニトロを焚いて当て、エネルギーを一度に取る | [design](features/smash-nitro/design.md) |
| ワープ | designed | MVP | 88マイルで次の時代へ。届かなければグリッチ着地 | [design](features/warp/design.md) |
| 相棒の乗り出し | designed | MVP | 3台で窓から乗り出して熱唱。相棒は傷つかない | [design](features/companion/design.md) |
| 音楽の反応 | designed | MVP | 連結数で歌が変わる。曲はトンネルで DJ のようにつなぐ | [design](features/music/design.md) |
| コース | designed | MVP | 骨格1本、9コーナー、立体交差。時代は着せ替え | [design](features/course/design.md) |
| クラッシュと残骸 | designed | MVP | 損は1周の中で閉じる。ぶつかった場所に残骸が残る | [design](features/crash-wreck/design.md) |
| カメラと画面表示 | designed | MVP | 速度は下中央。配置は全時代で同じ。光を弱める設定 | [design](features/camera-hud/design.md) |
| 車3台 | designed | MVP は1台、1.0 で3台 | つり合い、曲がる、頑丈 | [design](features/cars/design.md) |
| モードと続ける理由 | designed | MVP はアーケードのみ | デイリー・カオス、1周練習、解放、称号 | [design](features/modes/design.md) |
| 走行データと公平さ | designed | MVP は保存のみ | 手元に保存し、1.0 からファイルで渡す | [design](features/run-data/design.md) |

## Milestones

完了条件の全文は[範囲と完了条件](scope.md)にあります。

1. **M0 走り:** 灰色のコースと箱の車 · 完了: 普通に走れば88に届き、最終コーナーの失敗で届かなくなる
2. **M1 過去車:** 連結とスマッシュ · 完了: 初めての人が1レース目に3台連結へ入る(5人中4人)。1回目の Fun Test
3. **M2 音:** 4つに分けた曲 · 完了: 連結数の変化が1拍以内に音へ出る
4. **M3 相棒:** 乗り出し · 完了: 3台で乗り出し、クラッシュの瞬間は車内にいる
5. **M3.5 画質:** 80年代の最終直線 · 完了: ブラウザで 60 fps。1時代に何週かかるかを測る
6. **M4 ワープ:** 2時代をつなぐ · 完了: 出口とドロップのずれが1フレーム以内。2回目の Fun Test
7. **M5 判断:** Fun Test の3問で続けるかを決める
8. **1.0:** 5時代、3台、持ち込みの VRM、デイリー・カオス。そのあと 1.1 で近世、1.2 で近未来

## Decisions

却下した案と理由は[決定の詳細](decisions.md)にあります。日付はすべて 2026-12-23 です。

| ID | Decision | Affects |
|---|---|---|
| D-001 | 目的は総タイム1つ。演技の点は順位に使わない | [モード](features/modes/design.md) |
| D-002 | 既定の動きは連結。スマッシュはニトロで起こす | [トレイン](features/train/design.md)、[スマッシュ](features/smash-nitro/design.md) |
| D-003 | 過去車1台がニトロ1本ぶんのエネルギーを持つ。ニトロの源は過去車だけ | [スマッシュ](features/smash-nitro/design.md) |
| D-004 | スリップストリームは3台目で大きく伸ばす | [トレイン](features/train/design.md) |
| D-005 | 過去車は毎周4台。1周目から先客がいる | [過去車](features/past-cars/design.md) |
| D-006 | 数えるのは、前に連結している過去車だけ | [トレイン](features/train/design.md) |
| D-007 | 過去車の速さは記録を使わない | [過去車](features/past-cars/design.md) |
| D-008 | 過去車はプレイヤーとだけ干渉する | [過去車](features/past-cars/design.md) |
| D-009 | 周回は5で固定。88未達でも次の時代へ進む **(確認待ち)** | [ワープ](features/warp/design.md) |
| D-010 | トンネルは計測外。時間に効く入力は無い | [ワープ](features/warp/design.md) |
| D-011 | ニトロは3本まで。拍に合わせるボーナスは無い | [スマッシュ](features/smash-nitro/design.md) |
| D-012 | 88マイルは、最終直線でやっと届く速さ。1周は約1.43 km | [コース](features/course/design.md) |
| D-013 | コースは1本。バサースト型の筋書きに、立体交差とすり鉢を足す | [コース](features/course/design.md) |
| D-014 | すり鉢から出口直線までは、どの時代でも硬い路面 | [コース](features/course/design.md)、[走り](features/driving/design.md) |
| D-015 | グリップを横と縦に分ける | [走り](features/driving/design.md) |
| D-016 | 1周目は80年代、最終周は超未来、間は乱数 | [ワープ](features/warp/design.md) |
| D-017 | 手本の都市は時代ごとに1つ **(確認待ち)** | [コース](features/course/design.md) |
| D-018 | 3台の最高速と加速は同じ。差は横グリップと頑丈さ | [車3台](features/cars/design.md) |
| D-019 | キーボードが基準。補助は3段階 | [走り](features/driving/design.md) |
| D-020 | 相棒は傷つかない。声が無くても成り立つ | [相棒](features/companion/design.md) |
| D-021 | 歌の段階と曲は勝敗に効かない | [音楽](features/music/design.md) |
| D-022 | リアルタイム対戦は作らない | [モード](features/modes/design.md) |
| D-023 | 続ける理由は、自分の過去が貯まること | [モード](features/modes/design.md) |
| D-024 | MVP は2時代、1.0 は5時代、更新で7時代にする **(確認待ち)** | [範囲](scope.md) |
| D-025 | Fun Test は企画書の3問で判断する | [範囲](scope.md) |
| D-026 | 相棒は「LIVE」の小窓でも見せる。明滅は毎秒3回未満 | [カメラ](features/camera-hud/design.md) |
| D-027 | 走りの共有はファイルが先、mistlib は後 | [走行データ](features/run-data/design.md) |
| D-028 | 3DGS のワープ演出は 1.0 に入れない | [ワープ](features/warp/design.md) |
| D-029 | 残骸は自分の激突だけ。当たると砕けて消える | [クラッシュ](features/crash-wreck/design.md) |
| D-030 | 曲の作りと DJ のつなぎは開発指針の案を使う | [音楽](features/music/design.md) |

## Open questions

**確認待ち** — 下の推奨で書いてあります。変わったら該当する文書を直します。

| # | 決めること | 推奨 [ASSUMPTION] |
|---|---|---|
| Q1 | 車の見た目をどこまで変えるか | エンブレムと車名を消し、共通のラリーキットと独自の塗装を足す。#4 はドアを外す。架空の名前を付ける |
| Q2 | 商標を調べた結果しだいで、題名を変えてよいか | 公開前に調べ、ぶつかったら副題を足すか PARADOX を替える |
| Q3 | 1.0 を5時代で出し、近世と近未来を後から足してよいか | よい |
| Q4 | 手本の都市7つ | ハワイ島、カルカソンヌ、プラハ、東京、群馬の峠、重慶、シンガポール(軌道エレベーター) |
| Q5 | 88に届かなくても次の時代へ進めてよいか | よい。+3.0秒、ドロップなし、ニトロ0の「グリッチ着地」 |

- **まだ決めない:** 相棒の声。差し込み口だけ用意する。
- **危険:** いちばん大きいのは、連結が退屈か難しすぎるかに倒れること。M1 で測る。ほかは[心配な点と確かめ方](risks.md)。

## Change log

**0.1 (2026-12-23):** 初版。13機能を設計し、D-001〜D-030 を記録。
