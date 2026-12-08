db.entities.insertOne({
  _id: {id: 'd-3', type: 'Device', servicePath: '/'},
  attrNames: ['status', 'name'],
  attrs: {status: {type: 'Text', creDate: NOW, modDate: NOW, mdNames: []}, name: {type: 'Text', value: 'third', creDate: NOW, modDate: NOW, mdNames: []}},
  creDate: NOW,
  modDate: NOW,
  lastCorrelator: 'broker-suite'
});
