@setups @workholding @wizards
Feature: Workholding Automation Wizards
  As a CNC Machinist
  I want the Flip-Jig Wizard and Auto Soft-Jaw Wizard to create accurate registration holes, paired carryover setups, machinable jaw setups, and 3D-printable jaw meshes
  So that two-sided fixtures and custom vise jaws can be prepared accurately without manual geometry layout

  Scenario: Running the Flip-Jig Wizard creates flip-invariant dowel registration holes and a paired 180-degree carryover setup
    Given a setup with a 3D part model ready for two-sided machining
    When I run the Flip-Jig Wizard with generated pin diameter, pin count, and flip axis
    Then the generated dowel registration holes lie outside the part silhouette and remain invariant under a 180-degree flip
    And the wizard creates a paired 180-degree flipped setup with stock carryover and matching dowel keep-out bodies

  Scenario: Running the Auto Soft-Jaw Wizard creates a machinable soft-jaw setup and closed 3D-printable jaw meshes
    Given a setup with a 3D part model ready for vise clamping
    When I run the Auto Soft-Jaw Wizard with generated jaw dimensions, grip depth, and part clearance
    Then the wizard creates a machinable soft-jaw setup with clamping pocket geometry and machining operations
    And the generated fixed and movable 3D-printable jaw meshes are valid closed triangle meshes
