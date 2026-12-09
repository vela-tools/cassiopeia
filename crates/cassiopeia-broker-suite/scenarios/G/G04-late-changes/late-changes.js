var mark = db.entities.find({}, {modDate: 1}).sort({modDate: -1}).limit(1).next().modDate;
db.entities.updateOne({'_id.id': 'v-0001'}, {$set: {'attrs.speed.value': 777, 'attrs.speed.modDate': T(mark - 30), modDate: T(mark - 30)}});
db.entities.updateOne({'_id.id': 'v-0002'}, {$set: {'attrs.speed.value': 888, 'attrs.speed.modDate': T(mark - 120), modDate: T(mark - 120)}});
