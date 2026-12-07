@simulation @metrology
Feature: Surface Cutting-Speed and Finish-Estimate Heatmap
  As a CNC Machinist
  I want stock simulation to evaluate effective cutting speed, center-tip rubbing, velocity spikes, and estimated surface finish across machined surfaces and display them as viewport heatmaps
  So that I can spot low-speed rubbing zones, dwell marks, and rough finish areas before cutting metal or wood

  @ignore
  Scenario: Ball-nose finishing pass flags low-speed center-tip rubbing zones with quantitative surface speed and finish metrics
    Given a setup with a curved 3D part model inside raw stock and a ball-nose finishing pass
    When I generate toolpaths for the setup
    And I run stock simulation for the setup with surface cutting-speed and finish analysis enabled
    Then stock simulation reports finite effective surface speed, rubbing-zone percentage, and estimated surface finish metrics
    And stock simulation flags low-speed center-tip rubbing on shallow surfaces cut near the ball-nose tip

  @ignore
  Scenario: Simultaneous 4th-axis rotary machining evaluates combined linear and rotary surface velocity for spikes and dwell zones
    Given a 4th-axis rotary setup with a cylindrical part and a simultaneous 4th-axis finishing pass
    When I generate toolpaths for the setup
    And I run 4th-axis rotary stock simulation for the setup with surface cutting-speed and finish analysis enabled
    Then stock simulation reports combined linear-and-rotary effective surface velocity along with dwell and speed-spike percentages

  @ignore
  Scenario: Enabling surface cutting-speed and finish analysis leaves remaining-stock metrology and collision diagnostics unchanged
    Given a setup with a 3D part model inside larger raw stock and a facing operation
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    And I re-run stock simulation for the setup with surface cutting-speed and finish analysis enabled
    Then remaining-stock metrology and collision verification diagnostics match identically with and without surface finish analysis

  @ignore
  Scenario: Switching the 3D viewport between error, cutting-speed, and finish-estimate heatmaps updates the active display mode and legend cleanly
    Given an open desktop workspace with a completed stock simulation result
    When I switch the stock simulation viewport display between Error Heatmap, Cutting-Speed Heatmap, and Finish-Estimate Heatmap
    Then the 3D viewport updates its active stock heatmap mode and displays the matching scale legend without layout drift
