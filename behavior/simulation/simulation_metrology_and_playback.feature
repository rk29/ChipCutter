@simulation @metrology
Feature: Stock Simulation Metrology and Visual Preview Independence
  As a CNC Machinist
  I want stock simulation to report quantitative remaining-stock metrology and enabling smooth visual preview to leave metrology unchanged
  So that visual smoothing improves inspection clarity without altering measured stock deviations

  Scenario: Stock simulation reports quantitative remaining-stock metrology, and enabling smooth visual preview leaves metrology unchanged
    Given a setup with a 3D part model inside larger raw stock and a facing operation
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology
    And enabling smooth visual preview produces a display mesh while leaving remaining-stock metrology unchanged
