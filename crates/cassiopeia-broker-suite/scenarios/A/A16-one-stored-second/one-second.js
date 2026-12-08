function thing(id) {
  return {_id: {id: id, type: 'Thing', servicePath: '/'}, attrNames: ['level'], attrs: {level: {type: 'Number', value: 1, creDate: NOW, modDate: NOW, mdNames: []}}, creDate: NOW, modDate: NOW, lastCorrelator: 'broker-suite'};
}
db.entities.insertMany([thing('t-3'), thing('t-1'), thing('t-2')]);
