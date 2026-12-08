ALTER TABLE items ADD COLUMN note TEXT;
ALTER TABLE items ADD COLUMN note_pinyin TEXT NOT NULL DEFAULT '';
ALTER TABLE items ADD COLUMN note_revision INTEGER NOT NULL DEFAULT 0;
ALTER TABLE items ADD COLUMN edit_stamp BLOB NOT NULL DEFAULT X'';
UPDATE items SET edit_stamp=randomblob(16);
CREATE TRIGGER items_edit_insert AFTER INSERT ON items BEGIN
    UPDATE items SET edit_stamp=randomblob(16) WHERE id=new.id;
END;
CREATE TRIGGER items_edit_privacy AFTER UPDATE OF sensitive,expires_at ON items
WHEN old.sensitive IS NOT new.sensitive OR old.expires_at IS NOT new.expires_at BEGIN
    UPDATE items SET edit_stamp=randomblob(16) WHERE id=new.id;
END;

DROP TRIGGER items_search_insert;
DROP TRIGGER items_search_delete;
DROP TRIGGER items_search_update;
DROP TABLE items_fts;
CREATE VIRTUAL TABLE items_fts USING fts5(search_text,search_pinyin,note,note_pinyin,tokenize='trigram');
INSERT INTO items_fts(rowid,search_text,search_pinyin)
    SELECT m.search_id,i.search_text,i.search_pinyin FROM items i JOIN items_fts_map m ON m.item_id=i.id;
CREATE TRIGGER items_search_insert AFTER INSERT ON items BEGIN
    INSERT INTO items_fts_map(item_id) VALUES(new.id);
    INSERT INTO items_fts(rowid,search_text,search_pinyin,note,note_pinyin)
        SELECT search_id,new.search_text,new.search_pinyin,
            CASE WHEN new.sensitive<>1 THEN new.note END,
            CASE WHEN new.sensitive<>1 THEN new.note_pinyin END
        FROM items_fts_map WHERE item_id=new.id;
END;
CREATE TRIGGER items_search_delete BEFORE DELETE ON items BEGIN
    DELETE FROM items_fts WHERE rowid=(SELECT search_id FROM items_fts_map WHERE item_id=old.id);
    DELETE FROM items_fts_map WHERE item_id=old.id;
END;
CREATE TRIGGER items_search_update AFTER UPDATE OF search_text,search_pinyin,note,note_pinyin,sensitive ON items BEGIN
    UPDATE items_fts SET search_text=new.search_text,search_pinyin=new.search_pinyin,
        note=CASE WHEN new.sensitive<>1 THEN new.note END,
        note_pinyin=CASE WHEN new.sensitive<>1 THEN new.note_pinyin END
    WHERE rowid=(SELECT search_id FROM items_fts_map WHERE item_id=new.id);
END;
INSERT INTO items_fts(items_fts) VALUES('integrity-check');
