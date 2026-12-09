var stamp = T(1767261600);
db.entities.insertOne({_id: {id: 'g-1', type: 'Thing', servicePath: '/'}, attrNames: ['level'], attrs: {level: {type: 'Number', value: 1, creDate: stamp, modDate: stamp, mdNames: []}}, creDate: stamp, modDate: stamp, lastCorrelator: 'broker-suite'});
db.entities.updateOne({'_id.id': 'g-1'}, {$set: {'attrs.level.value': 2}});
