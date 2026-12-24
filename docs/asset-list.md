# 素材一覧

2026-12-23 時点。GDD の材料です。**自作は可能な限り減らす**方針で、「手持ち → 無料(CC0など) → ストアで追加」の順に当てます。

- 手持ちのパッケージは名前だけを確認した。中身はまだ開いていない。
- 追加候補の価格、枚数、三角形の数は、商品ページの記載(税別の米ドル)。見た目は商品画像だけで確認した。
- ストアの商品は、AssetBank を開いた状態で商品ページの「Open in Unity」を押して入れる(手順は開発指針の9章)。価格が表示されていても、このアカウントではそのまま入ることがある。**「Open in Unity」ではなく購入ボタンが出た商品は、買う前に確認を取る。**
- Unity 用のシェーダー、スクリプト、VFX は動かない。使うのは形、画像、音、動きだけ。

**調達の状態(2026-12-23)**: この一覧の追加候補21件と CC0 の素材は、すべてダウンロード済み。表の「追加」は入手済みと読み替える。置き場と取り出し方は[素材の置き場](asset-storage.md)、利用権の確認は [#6](https://github.com/Gazelle221B/paradox-rally-88/issues/6)。

## 主役

| 要るもの | 使うもの | 状態 |
|---|---|---|
| 主役の車 | 1980s Classic Car #4 Variant、#2 Fully Featured、Muscle Car #3 Variant | **決定**。G ドライブにダウンロード済み |
| 既定の相棒 | **アイリス(Ailis)** | 入手済み(2026-12-23)。有力候補(ユーザー提案)。下の節を参照 |
| 相棒の踊り | [Human Dance Animations FREE](https://assetstore.unity.com/packages/3d/animations/human-dance-animations-free-161313)(120 BPM、無料) | 追加 |
| 運転・助手席の姿勢 | [Tactical Car Driving](https://assetstore.unity.com/packages/3d/animations/tactical-car-driving-373432)($12.99、278種) | 追加 |

座って踊る専用の動きは見つからなかった。下半身は座り姿勢、上半身は踊り、と合成する。

## 主役の車を取り込んだ結果(2026-12-23)

| 車 | 大きさ(長さ×幅×高さ、m) | 使うファイル(`G:\AssetBank\Export\` の下) |
|---|---|---|
| 1980s Classic Car #4 Variant | 4.19×2.15×1.05 | `1980s Classic Car #4 Variant/URP/Prefabs/1980sClassicCar#4.glb` |
| 1980s Classic Car #2 | 4.59×1.88×1.41 | `1980s Classic Car #2 Fully Featured/Prefabs/1980sClassicCar#2.fixed.glb` |
| 1980s Muscle Car #3 Variant | 4.82×1.97×1.26 | `1980s Muscle Car #3 Variant/URP/Prefabs/1980sMuscleCar#3.glb` |

- 3台とも、タイヤ、ドア、ハンドル、前照灯が別の部品に分かれている。
- #2 は材質が Built-in 用だけなので、書き出すと色、金属感、つやが抜ける。`tools/fix_builtin_materials.py` で Unity の材質ファイルの値を戻したものが `.fixed.glb`。
- #4 と #3 の車体には、接地の影用の板(材質名に `Shadow`)が一緒に入っている。影をエンジンで描くなら外す。
- 1つの glb に4段階の細かさが全部入っている。使う前に段階ごとに分ける。
- 車内、車体、ナンバー、タイヤの主な画像と外観には、メーカー名やロゴは見当たらなかった。ナンバーは無地。形は実在の車に似ているので、宣伝文に車名を書かない。
- #2 に付く第三者ライセンスの文書は、モデルと画像がどちらも作者の自作だと示すもので、追加の条件はない。

## 時代ごとの景色

| 時代 | 手持ち | 追加の第一候補 |
|---|---|---|
| 古代 | Forest / Mountain Environment - Dynamic Nature | [Realistic Dinosaur Pack](https://assetstore.unity.com/packages/3d/characters/creatures/realistic-dinosaur-pack-116979)($40、7種、動き付き)、[L.V.E 2019](https://assetstore.unity.com/packages/tools/terrain/l-v-e-2019-lava-volcano-environment-2019-147383)($35、溶岩の岩と地面)、[Ferns Package](https://assetstore.unity.com/packages/3d/vegetation/plants/ferns-package-222003)($5.99、シダ27種) |
| 中世 | Meadow Environment、Country Landscape | [Crusader Castle](https://assetstore.unity.com/packages/3d/environments/historic/crusader-castle-206821)($44.99、379部品、3段階の形)、[Mounted Knight](https://assetstore.unity.com/packages/3d/characters/humanoids/humans/mounted-knight-7269)($35、騎士と馬、動き37種) |
| 近世 | OWA City Core Kit | [Historical Old City](https://assetstore.unity.com/packages/3d/environments/historic/historical-old-city-181409)($19.99、石畳の街。電柱は外す)、[Theatre](https://assetstore.unity.com/packages/3d/environments/historic/theatre-exterior-and-interior-pack-158203)($9.99)、[Horse Drawn Carriage](https://assetstore.unity.com/packages/3d/vehicles/land/horse-drawn-carriage-collection-114904)($14.99)、[Napoleonic Character Pack](https://assetstore.unity.com/packages/3d/characters/humanoids/napoleonic-character-pack-74630)($15) |
| 1970〜80年代 | Racing Track - Night City、Japanese City、Japanese Night City、50s 60s and 70s Variant Car Pack | なし |
| 現代 | Mountain Valley - Scene HQ、Racing Track 2、High Speed Race Track、Realistic Race Track Airfield、HQ Car Collection、High Detail City 2 | なし |
| 近未来 | HONG KONG Chinese City | [Cyberpunk Megapolis](https://assetstore.unity.com/packages/3d/environments/sci-fi/cyberpunk-megapolis-376952)($22.49、高層ビルと高架。商品ページに AI 使用の表示あり)、[Fly Cars Pack](https://assetstore.unity.com/packages/3d/vehicles/land/fly-cars-pack-162746)($4.99、空飛ぶ車12台) |
| 超未来 | なし | [Circular Sci-Fi space station](https://assetstore.unity.com/packages/3d/environments/sci-fi/circular-sci-fi-space-station-313412)($24.99、環状の基地)、[Space Skyboxes 4K Free](https://assetstore.unity.com/packages/2d/textures-materials/sky/space-skyboxes-4k-free-354458)(無料) |

## 全時代で使うもの

| 要るもの | 使うもの | 追加費用 |
|---|---|---:|
| 路面の画像 | [Poly Haven](https://polyhaven.com/license)、[ambientCG](https://docs.ambientcg.com/license/)(どちらも CC0)。濡れたアスファルト、砂利、泥、石畳、岩、鋼板がそろう | 0 |
| 空と映り込み | Poly Haven の HDRI(CC0) | 0 |
| 路面の汚れ、道路小物、障害物 | Road Decal Pack 01、Road Props Collection、Industrial Shipping Container Pack(手持ち) | 0 |
| 観客と街の人 | Realistic Modern Character Pack、Audience and Spectators Animation Pack(手持ち)。80年代の服は画像を描き替える | 0 |
| 爆発、煙、火 | [Unity Labs の連番画像](https://unity.com/blog/engine-platform/free-vfx-image-sequences-flipbooks)(CC0)。足りなければ [Realistic 6D Lighting Explosions](https://assetstore.unity.com/packages/vfx/particles/fire-explosions/realistic-6d-lighting-explosions-pack-291615)($8) | 0〜8 |
| 壊れた車 | [Destroyed car](https://assetstore.unity.com/packages/3d/vehicles/destroyed-car-139331)($4.99) | 4.99 |
| エンジン音、タイヤ音 | Muscle Car / JDM / Exotic / Vintage / Rally Engine Sounds、Wheel Debris Sounds など(手持ち) | 0 |
| 画面の操作音 | UI SFX Mega Pack(手持ち) | 0 |
| 雨、風、雷 | Ambient Sounds、Enviro 3(手持ち。中に入っているかは要確認) | 0 |
| 恐竜の声 | [Dinosaur Vocalizations](https://assetstore.unity.com/packages/audio/sound-fx/creatures/dinosaur-vocalizations-218278)($15、228音) | 15 |
| 歓声 | [Sports Crowd Reactions](https://assetstore.unity.com/packages/audio/sound-fx/sports-crowd-reactions-66557)($13.99) | 13.99 |
| 衝突音 | [Impacts & Breaks](https://assetstore.unity.com/packages/audio/sound-fx/foley/impacts-breaks-destruction-crash-sound-fx-pack-402352)($9.99) | 9.99 |
| 時空移動の音 | [Sci-Fi Whoosh](https://assetstore.unity.com/packages/audio/sound-fx/sci-fi-whoosh-sound-effects-pack-222788)($4.99) | 4.99 |

ストアで追加する第一候補をすべて買う場合の表示価格は、主役の車3台を除いて約 $343 です。

## 自作するもの

素材では代えられないものだけを残します。

- **コースの骨格**(曲がる順番、合流ゾーン、最終直線)。全時代で共通のため。
- **超未来の光ファイバーの道**と、時空移動のトンネル。形ではなく計算で描く。
- **過去車のホログラム**。主役の車の形を使い、材質だけ変える。
- 溶岩の流れ、立体広告、雨と濡れ、火花、ガラス片。画像は素材を使い、動きだけ作る。
- 描画、走り、音の切り替えのプログラム。

## 既定の相棒の候補

**第一候補: アイリス(Ailis)。** 公式の設定が「歌うアンドロイド」で、ヘッドホンを着けています。相棒が歌うこのゲームに合います。

[Ailis Art License](https://anotherball.notion.site/Ailis-Art-License-061c018f211b40d59874d2cf30234218) の原文(2023-05-01 更新)で確かめたこと:

| 項目 | 内容 |
|---|---|
| ゲームに使えるか | 使える。利用範囲に「アプリ、ゲーム、音楽、音声作品や2D/3Dモデルなどの作成、配信、販売」と書かれている |
| 費用 | 無料。個人・法人、営利・非営利を問わない。累計収益が200万ドルを超えるときは許諾が要る |
| 表記 | 「Fan creation of Ailis by IZUMO.com」を概要欄などに書く |
| 形式 | VRM、FBX、Blender、Maya、3ds Max、MMD、Unity、Live2D。VRM の基本の表情と揺れものは設定済み。2023-06 の Ver2.0 で表情が追加された |
| 生成 AI | **アイリスの素材を使った AI 学習と AI 画像生成は、個人利用だけ。** ゲームの絵や宣伝動画を、アイリスの素材から AI で作らない |
| 避けること | 公式と誤解される題名や見せ方、暴力的な表現、公序良俗に反する使い方 |
| 書かれていないこと | 元のモデルファイルをそのまま再配布してよいか。ブラウザ版ではデータが利用者に届くので、VRM を直接置かず pak に固める |

- CC0 ではなく、著作権は IZUMO(現 AnotherBall)にある。規約は予告なく変わることがあるので、入手した日の規約を保存しておく。
- 配布元の izumo.com は 2026-12-23 時点でつながらないが、公式のフォームから Ver.2.0 一式(207ファイル、約537MB)を入手できた。入手日の規約も全文を保存した。
- 直近使う VRM、設定画、説明書は `G:\AssetBankWork\pr88\ailis\`、残りは Google ドライブの `PARADOX RALLY 88/Ailis/`(非公開)に置く。`manifest.json` に全ファイルの SHA-256 がある。
- CoeFont 以外の AI で作った声や歌をアイリスに当てることは、Art License に書かれていない。2026-12-25 のユーザー決定(D-067)により、GitHub Pages の試遊版には Fish Audio で作った声C(`companion.pak`)を含め、クレジットに非公式の生成AI音声である旨を明記する。公開前(1.0)に AnotherBall へ問い合わせるかどうかは [#9](https://github.com/Gazelle221B/paradox-rally-88/issues/9) で追跡する。

### アイリスの VRM を調べた結果

`Ailis_to_VRM_2.0.vrm`(VRM 0.x、約41MB)。

| 項目 | 値 | ゲームで使うときの扱い |
|---|---|---|
| 三角形 | 約21.5万 | ブラウザ版には重い。遠目用も含めて減らす |
| 画像 | 4096四方が6枚、2048四方が7枚、ほか12枚 | 圧縮なしで描画メモリに載せると約660MB(計算値)。縮小と圧縮が必須 |
| 部品 | メッシュ16、材質12、骨組みの節180 | 材質と画像の重複をまとめる |
| 口の形 | あいうえお5種と、英語の発音向けの15種 | **日本語と英語の歌の口パクに使える** |
| 表情 | 喜怒哀楽、困り、ジト目、ドヤ、左右のウインクなど | 足りる |
| 揺れもの | 6組、23本。当たり判定21組 | 車外へ乗り出したときに車体と重ならないかは未確認 |
| 材質 | MToon(アニメ調) | 写実的な車や景色となじませる調整が要る |

- VRM に埋め込まれた利用条件は、誰でも使用可、商用可、**暴力表現は不可、性的表現は不可**。スマッシュや事故で、アイリスがけがをする、苦しむといった見せ方はしない。
- 乗り出すポーズでの髪、服、ヘッドホンの破綻は未確認。

### アイリスの声

**未定(2026-12-23)。あとで考える。CoeFont ではない別の声にする可能性が高い。** 以下は、CoeFont を検討したときの調査の控え。アイリスの公式の声は [CoeFont で作られたもの](https://coefont.cloud/casestudy/29__nx2djd)で、[日本語](https://coefont.cloud/coefonts/f2ca9a5c-791c-4361-a5b6-a1ec95efe4ff)、[英語](https://coefont.cloud/coefonts/41ee79b2-a15e-4b89-b824-9059a968b578)、中国語が 2026-12-23 時点で載っている。

| 項目 | 確かめたこと(2026-12-23、公式ページと[利用規約の英語版](https://coefont.notion.site/Terms-of-Service-2557427ab234802882c9f33b3dbcd619)) |
|---|---|
| 解約後の商用利用 | できる。[公式 FAQ](https://coefont.cloud/faq) に、Standard は解約後も継続して商用利用できると書かれている |
| 料金と量 | [日本語の料金ページ](https://coefont.cloud/selectPlan)では月 3,300 円(税込、最初の6か月。その後 4,400 円)、月 80,000 文字。クレジットカード払いで毎月自動更新 |
| 解約するとき | CoeFont 側に保存した音声は消える。**先に全部ダウンロードする** |
| 作った音声をそのままゲームで流す | Standard なら商用でもできる |
| **ほかの音声 AI の Reference(声の見本)にする** | **許可なしではできない。** 第15条1項 m が、他人の声のモデルで作った音声から AI の声を作ることを禁じている。同項 l は、音声データを機械学習に使うことも禁じている |

- 許可がない間は、CoeFont の音声を Fish Audio や Breeze に見本として渡さない。
- 許可なしで進める場合は、アイリスのセリフを全部 CoeFont で作り、音声ファイルとして収録する。掛け声と路面の案内は決まった文なので、この形で足りる。
- 見本として使いたい場合は、契約の前に CoeFont と AnotherBall の両方に問い合わせる。
- 契約する前に、セリフを日本語と英語で全部書き出しておく。契約中に作り直しまで終える。
- CoeFont は読み上げ用なので、歌は別に考える。

控えの候補:

| 候補 | 良い点 | 気をつける点 |
|---|---|---|
| [つくよみちゃん公式3Dモデル タイプA](https://tyc.rei-yumesaki.net/material/avatar/3d-a/) | 公式 VRM。ソフトへの収録を原文で許可。無改変データもソフトに収録する形なら再配布可 | クレジット必須。利用者にも規約を守ってもらう文面が要る |
| [ユニティちゃん](https://unity3d.jp/unity-chan/license?lang=ja) | Unity 以外のエンジンでも使える。歌と踊りの公式データがある | 公式 VRM がなく、変換が要る。ライセンス表記とファイル一式を付ける |

- Aplaybox(模之屋)では、ゲームに入れてよいと明記されたオリジナルキャラは見つからなかった。個別のモデルのページは読めていない。
- VRChat 向けに BOOTH で売られているアバターは、ゲームに入れてよい場合でも「簡単に取り出せない形」を条件にするものが多い。ブラウザ版で使うなら、作者への確認が要る。

## 規約で気をつけること

- **素材を並べただけのゲームにはできない。** [Asset Store の規約](https://unity.com/legal/as-terms)は、十分な量の独自の内容と組み合わせることを求めている(調査担当の読み取り。公開前に原文を読み直す)。コース、過去の自分と走る仕組み、曲がその部分になる。
- **ストアの素材を生成 AI に入力しない。** 同じ規約に、同意なく AI の入力に使うことを禁じる条文がある(同上)。車の絵や動画は、AI ではなく実際の描画で作る。
- 素材ファイルは Git に入れず、ゲームには pak に固めて入れる。
