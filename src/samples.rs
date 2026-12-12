//! Original, offline stories for the optional first-run shelf.

use kanso_formats::ImportedBook;
use std::io::Write;
use std::path::Path;

const STORIES: &[(&str, &str)] = &[
    (
        "潮汐邮局 第1卷 · 夜班",
        "第一章 没有地址的信\n入夜，林澈把邮局的挂钟拨慢了七分钟。\n海雾刚好涌上台阶。第七声钟响过，门外有人把一封湿漉漉的信塞了进来。信封上的邮票已经停用二十年了。\n收件人写着林澈，寄件人也是。\n\n第二章 钥匙\n林澈沿着封口拆开信。里面掉出一枚铜钥匙，系着一根蓝线。\n“别开灯。”窗外的守塔人说。\n林澈抬起头，才发现整个海湾都暗了。",
    ),
    (
        "潮汐邮局 第2卷 · 灯塔",
        "第一章 守塔人\n守塔人领着林澈穿过退潮的海床。星光落在脚下，照出两排通向海里的铁轨。\n“这条路每天只开七分钟。”她说。\n\n第二章 末班车\n林澈把铜钥匙插进车门，车厢里空无一人。每张椅子上，都放着一封没有寄出的信。",
    ),
    (
        "潮汐邮局 第3卷 · 归航",
        "第一章 寄往明天\n林澈在最后一个座位上找到了自己的信。背面是小时候画的灯塔，灯光向下，照着海底。\n\n第二章 回信\n天亮之前，守塔人送他回到邮局。林澈把挂钟拨快了七分钟，在空白信纸上郑重地写下第一行。\n“给下一个值夜班的人。”",
    ),
    (
        "雨の駅 · 雨中的车站",
        "第一章 雨音\n駅の時計が止まった朝、雨の音だけが正確だった。\n车站的钟停了的那个早晨，只有雨声依然准时。\n\n傘を閉じると、小さな海が足元にできた。\n收起伞，脚边就有了一小片海。",
    ),
    (
        "A Map of Quiet Places",
        "Chapter 1 The Orchard\nEvery winter, Ada drew a new map of the orchard. She drew the silence between trees in blue.\n\nChapter 2 Spring\nBy March the blue had vanished. In the margins of the map she wrote down the names of birds.",
    ),
];

pub(crate) fn install(root: &Path) -> Result<Vec<ImportedBook>, String> {
    let dir = root.join("kanso-samples-v1");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    STORIES
        .iter()
        .map(|(title, body)| {
            let path = dir.join(format!("{title}.txt"));
            match std::fs::File::create_new(&path) {
                Ok(mut file) => file.write_all(body.as_bytes()).map_err(|e| e.to_string())?,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.to_string()),
            }
            kanso_formats::import(&path).map_err(|e| e.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn offline_samples_are_repeatable_and_sequenced() {
        let root = std::env::temp_dir().join(format!(
            "kanso-sample-test-{}-{}",
            std::process::id(),
            kanso_core::now_ms()
        ));
        std::fs::create_dir(&root).unwrap();
        let books = super::install(&root).unwrap();
        assert_eq!(books.len(), 5);
        assert_eq!(books[0].chapters.len(), 2);
        assert_eq!(books[2].book.series_index, Some(3));
        assert_eq!(books[1].book.id, super::install(&root).unwrap()[1].book.id);
        std::fs::remove_dir_all(root).unwrap();
    }
}
