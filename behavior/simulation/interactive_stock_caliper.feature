@simulation @measurement
Feature: Interactive Simulated Stock Caliper and Depth Probe
  As a CNC Machinist
  I want to probe simulated remaining stock after simulation at any point, along any caliper ray, across holding tabs, across carved grooves, and along rotary zones
  So that I can verify cut depths, undercut cavities, tab bridge thicknesses, groove widths, and rotary stub radii before cutting metal

  @ignore
  Scenario: Point surface probe on simulated stock reports local cut depth and target surface deviation
    Given a variable "pocket_depth" with an arbitrary value between 2.0 and 5.0
    And a prismatic-pocket-block 3D model with pocket depth $pocket_depth mm
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    And setup stock simulation has completed
    When I probe the simulated stock surface at the pocket floor center
    Then I expect that probed stock cut depth is between $(pocket_depth - 0.15) and $(pocket_depth + 0.15) mm
    And I expect that probed stock target deviation is between -0.15 and 0.15 mm

  @ignore
  Scenario: Vertical caliper ray through a simulated T-slot undercut reports separate solid spans and internal cavity height
    Given a variable "slot_height" with an arbitrary value between 3.0 and 5.0
    And a t-slot-block 3D model with undercut slot height $slot_height mm
    And a 3-axis setup with rectangular-box stock
    And a slot-undercut operation with a t-slot cutter
    And baseline toolpaths have been generated for the setup
    And setup stock simulation has completed
    When I cast a vertical caliper ray through the simulated T-slot overhang
    Then I expect that probed stock solid span count is >= 2
    And I expect that probed stock undercut cavity height is between $(slot_height - 0.25) and $(slot_height + 0.25) mm

  @ignore
  Scenario: Holding-tab caliper verifies remaining tab bridge height above the adjacent through-cut kerf
    Given a variable "tab_height" with an arbitrary value between 1.5 and 3.5
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter and holding tabs of height $tab_height mm
    And baseline toolpaths have been generated for the setup
    And setup stock simulation has completed
    When I measure holding-tab bridges on the simulated stock
    Then I expect that measured tab bridge height is between $(tab_height - 0.25) and $(tab_height + 0.25) mm
    And I expect that measured adjacent kerf clearance reaches the stock bottom within 0.25 mm

  @ignore
  Scenario: Groove cross-section caliper measures top width, bottom width, and depth across a tapered cut
    Given a variable "groove_depth" with an arbitrary value between 1.5 and 3.5
    And a flat-plaque 3D model
    And a 3-axis setup with rectangular-box stock
    And an engraving operation with a v-bit cutter at depth $groove_depth mm
    And baseline toolpaths have been generated for the setup
    And setup stock simulation has completed
    When I measure the simulated groove cross-section width
    Then I expect that measured groove top width is > measured groove bottom width
    And I expect that measured groove depth is between $(groove_depth - 0.2) and $(groove_depth + 0.2) mm

  @ignore
  Scenario: Rotary axial zone caliper compares unmachined holding-stub radius against machined barrel radius
    Given a rotary-cylinder-with-pocket 3D model
    And a 4-axis rotary setup with cylindrical stock
    And a rotary-indexed operation with a flat-endmill cutter preserving end holding stubs
    And baseline toolpaths have been generated for the setup
    And setup stock simulation has completed
    When I measure rotary axial zones on the simulated cylindrical stock
    Then I expect that measured rotary stub minimum radius is > measured rotary machined maximum radius

  @ignore
  Scenario Outline: Probing simulated stock with an invalid <fault> caliper request is rejected with a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I submit an invalid <fault> stock caliper query
    Then the stock caliper query is rejected with a <fault> error

    Examples:
      | fault                    |
      | unsimulated-setup        |
      | zero-length-ray          |
      | out-of-range-setup-index |
