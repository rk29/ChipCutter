@gui @browser
Feature: Project Browser Controls, Inline Renaming, and Context Menus
  As a CNC Machinist
  I want Project Browser row controls to stay stationary on hover with Delete safely isolated, inline renaming to commit or cancel cleanly, and context menu actions to support Undo
  So that I can manage operations, keep-out regions, setups, fixtures, and tools in the Project Browser safely and efficiently

  Scenario: Hovering over a hidden operation's visibility or suppression control keeps it stationary and prevents Delete from appearing under the cursor
    Given an open project containing a hidden operation in the Project Browser
    When I hover over the hidden operation's visibility control in the Project Browser
    And I click the hidden operation's visibility control to toggle visibility
    Then the operation's visibility and suppression controls remain stationary on hover with Delete and Duplicate positioned strictly to the left
    And clicking the visibility slot toggles the operation's visibility without deleting or duplicating it

  Scenario: Hovering over keep-out and setup rows in the Project Browser keeps status controls stationary and places Delete leftmost
    Given an open project containing a keep-out region and setups in the Project Browser
    When I hover over and click the keep-out region's suppression control in the Project Browser
    And I hover over the single setup row in the Project Browser
    And I add a second setup and hover over the first setup row in the Project Browser
    Then the keep-out suppression control stays stationary on hover with Delete leftmost and toggles suppression without deleting the keep-out region
    And adding a second setup keeps the setup action controls stationary while placing the Delete control leftmost

  Scenario: Renaming an item inline in the Project Browser commits on Enter, cancels on Escape, and supports atomic Undo
    Given an open project containing a named operation in the Project Browser
    When I start inline renaming on the operation in the Project Browser
    And I type a temporary name and cancel inline renaming with Escape
    And I rename the operation inline to a new name and commit with Enter
    And I invoke Undo in the Project Browser
    Then canceling inline rename preserves the original operation name
    And committing inline rename with Enter applies the new operation name
    And invoking Undo restores the original operation name

  Scenario: Project Browser context menu actions apply or suppress keep-out regions, duplicate setups and fixtures, and sync tools from the machine library with Undo
    Given an open project in the Project Browser with a keep-out region, embedded tool, setup, fixture, sketch, and up-to-date operation
    When I apply and suppress the keep-out region from its Project Browser context menu
    And I invoke Undo in the Project Browser
    And I duplicate the setup from its Project Browser context menu
    And I invoke Undo in the Project Browser
    And I sync the embedded tool from the machine library via the Project Browser context menu
    And I invoke Undo in the Project Browser
    And I duplicate the fixture from its Project Browser context menu
    And I invoke Undo in the Project Browser
    And I collapse and expand all tree children from the project root context menu
    Then applying and suppressing the keep-out region updates the operation and reverts cleanly on Undo
    And duplicating the setup or fixture updates the project and reverts cleanly on Undo
    And syncing the embedded tool from the machine library marks affected operations as out of date and reverts cleanly on Undo
    And collapsing and expanding all tree children hides and reveals nested items in the Project Browser
