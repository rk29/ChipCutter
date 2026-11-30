@cam @chamfer @engraving
Feature: Edge Chamfering and Curve Trace Engraving
  As a CNC Machinist
  I want edge chamfering to break edges cleanly clear of adjacent lower floors and curve trace engraving to follow single-line strokes accurately
  So that deburred edges stay gouge-free and engraved markings match the drawn strokes

  Scenario: Edge chamfering machines chamfers cleanly clear of adjacent floors
    Given a setup with a stepped part configured with an edge chamfer operation whose tip depth stays clear of the adjacent lower floor
    When I generate toolpaths for the setup
    Then the chamfer toolpath cuts along the offset upper edge at the exact chamfer tip depth strictly above the adjacent lower floor

  Scenario: Curve trace engraving follows open single-line strokes at the configured cutting depth
    Given a setup on flat stock with open single-line strokes configured for a curve trace engraving operation at a positive cutting depth
    When I generate toolpaths for the setup
    Then the engraving toolpath traces every open stroke along its centerline at the configured cutting depth and retracts between strokes
