@simulation @metrology
Feature: Stock Simulation Metrology and Visual Preview Independence
  As a CNC Machinist
  I want stock simulation to report quantitative remaining-stock metrology and enabling smooth visual preview to leave metrology unchanged
  So that visual smoothing improves inspection clarity without altering measured stock deviations

  Scenario: Stock simulation reports quantitative remaining-stock metrology, and enabling smooth visual preview leaves metrology unchanged
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology
    And enabling smooth visual preview produces a display mesh while leaving remaining-stock metrology unchanged
