function entity(id, type) {
  return {_id: {id: id, type: type, servicePath: '/'}, attrNames: ['line'], attrs: {line: {type: 'Text', value: id, creDate: NOW, modDate: NOW, mdNames: []}}, creDate: NOW, modDate: NOW, lastCorrelator: 'broker-suite'};
}
db.entities.insertMany([entity('rs-1', 'Road Segment'), entity('g-1', 'größe')]);
